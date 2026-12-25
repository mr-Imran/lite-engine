//! What the user has set in Windows about how programs look and move.

use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct System {
    /// Programs, and Windows itself with its taskbar.
    pub light: bool,
    pub light_taskbar: bool,
    pub accent: [u8; 3],
    /// "Animation effects".
    pub moves: bool,
    /// "Transparency effects".
    pub clear: bool,
    pub saves_battery: bool,
}

fn number(place: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut value, mut size) = (0u32, 4);
    let into = Some((&raw mut value).cast());
    unsafe { RegGetValueW(HKEY_CURRENT_USER, place, name, RRF_RT_REG_DWORD, None, into, Some(&mut size)) }.is_ok().then_some(value)
}

/// The blue of Windows, if it says nothing.
const BLUE: [u8; 3] = [0x00, 0x78, 0xD4];

impl System {
    /// Asks Windows. Cheap, but not for every frame: Windows says when something has changed.
    pub fn now() -> Self {
        let personal = |name| number(w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), name).unwrap_or(1) != 0;
        let accent = number(w!("Software\\Microsoft\\Windows\\DWM"), w!("AccentColor")).map(|accent| {
            let [r, g, b, _] = accent.to_le_bytes();
            [r, g, b]
        });
        let mut moves = BOOL::from(true);
        let _ = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut moves).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
        let mut power = SYSTEM_POWER_STATUS::default();
        let _ = unsafe { GetSystemPowerStatus(&mut power) };
        let mut system = Self {
            light: personal(w!("AppsUseLightTheme")),
            light_taskbar: personal(w!("SystemUsesLightTheme")),
            accent: accent.unwrap_or(BLUE),
            moves: moves.as_bool(),
            clear: personal(w!("EnableTransparency")),
            saves_battery: power.SystemStatusFlag == 1,
        };
        // For tests, which must not change what the user has set: such as "dark still solid".
        for word in std::env::var("LITE_ENGINE_LOOK").unwrap_or_default().split_whitespace() {
            match word {
                "dark" => (system.light, system.light_taskbar) = (false, false),
                "light" => (system.light, system.light_taskbar) = (true, true),
                "still" => system.moves = false,
                "solid" => system.clear = false,
                _ => {}
            }
        }
        system
    }
}
