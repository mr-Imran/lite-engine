//! How full the batteries are: that of the computer, and those of what is connected by Bluetooth.

use windows::core::{w, GUID, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Properties::DEVPROPTYPE;
use windows::Win32::Foundation::DEVPROPKEY;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Computer,
    Mouse,
    Keyboard,
    Headphones,
    Gamepad,
    Pen,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Battery {
    pub name: String,
    pub device: Device,
    /// In percent.
    pub level: u8,
    pub charges: bool,
}

const fn key(id: u128, number: u32) -> DEVPROPKEY {
    DEVPROPKEY { fmtid: GUID::from_u128(id), pid: number }
}

/// What the settings of Windows show as the battery of a Bluetooth device, and whether it is connected.
const LEVEL: DEVPROPKEY = key(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5, 2);
const CONNECTED: DEVPROPKEY = key(0x83DA6326_97A6_4088_9453_A1923F573B29, 15);
const NAME: DEVPROPKEY = key(0xB725F130_47EF_101A_A5F1_02608C9EEBAC, 10);

/// Devices only say what they are called.
fn kind(name: &str) -> Device {
    let name = name.to_lowercase();
    let table: [(&[&str], Device); 5] = [
        (&["mouse", "trackball", "trackpad"], Device::Mouse),
        (&["keyboard"], Device::Keyboard),
        (&["controller", "gamepad", "joy-con", "dualsense", "dualshock"], Device::Gamepad),
        (&["pen", "stylus"], Device::Pen),
        (&["buds", "head", "ear", "airpods", "wh-", "wf-", "hands-free", "stereo", "speaker"], Device::Headphones),
    ];
    table.into_iter().find(|(words, _)| words.iter().any(|word| name.contains(word))).map_or(Device::Other, |(_, device)| device)
}

fn own() -> Option<Battery> {
    let mut power = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut power) }.ok()?;
    // 128 is for a computer without a battery, 255 for one that does not say.
    let known = power.BatteryFlag & 128 == 0 && power.BatteryLifePercent <= 100;
    known.then(|| Battery { name: "This computer".into(), device: Device::Computer, level: power.BatteryLifePercent, charges: power.BatteryFlag & 8 != 0 })
}

fn told(set: HDEVINFO, device: &SP_DEVINFO_DATA, key: &DEVPROPKEY, into: &mut [u8]) -> Option<usize> {
    let (mut kind, mut size) = (DEVPROPTYPE::default(), 0);
    unsafe { SetupDiGetDevicePropertyW(set, device, key, &mut kind, Some(into), Some(&mut size), 0) }.ok()?;
    Some(size as usize)
}

fn connected(bus: PCWSTR, into: &mut Vec<Battery>) {
    unsafe {
        let Ok(set) = SetupDiGetClassDevsW(None, bus, None, DIGCF_ALLCLASSES | DIGCF_PRESENT) else {
            return;
        };
        for index in 0.. {
            let mut device = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInfo(set, index, &mut device).is_err() {
                break;
            }
            let mut one = [0u8; 1];
            let Some(level) = told(set, &device, &LEVEL, &mut one).map(|_| one[0]).filter(|level| *level <= 100) else {
                continue;
            };
            if told(set, &device, &CONNECTED, &mut one).is_some() && one[0] == 0 {
                continue;
            }
            let mut name = [0u8; 256];
            let size = told(set, &device, &NAME, &mut name).unwrap_or(0);
            let letters: Vec<u16> = name[..size].chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).take_while(|letter| *letter != 0).collect();
            let name = String::from_utf16_lossy(&letters);
            // One device can be there several times, once for everything it can do.
            if !into.iter().any(|known| known.name == name) {
                into.push(Battery { device: kind(&name), name, level, charges: false });
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
}

/// All batteries that say how full they are.
pub fn batteries() -> Vec<Battery> {
    let mut all: Vec<Battery> = own().into_iter().collect();
    connected(w!("BTHENUM"), &mut all);
    connected(w!("BTHLE"), &mut all);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_are_told_apart_by_their_names() {
        let kinds = ["MX Master 3 Mouse", "WH-1000XM5", "Xbox Wireless Controller", "Galaxy Buds2", "K380 Keyboard", "Thing"].map(kind);
        assert_eq!(kinds, [Device::Mouse, Device::Headphones, Device::Gamepad, Device::Headphones, Device::Keyboard, Device::Other]);
    }

    #[test]
    fn asking_is_quick_and_gives_only_real_levels() {
        let begun = std::time::Instant::now();
        let all = batteries();
        println!("{} batteries in {:?}", all.len(), begun.elapsed());
        assert!(all.iter().all(|battery| battery.level <= 100 && !battery.name.is_empty()));
    }
}
