//! Small questions to Windows.

use std::sync::OnceLock;
use windows::core::{w, Owned, PCWSTR, PWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;

/// Letters for functions of Windows, with the zero at the end.
pub(crate) fn to_wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// This copy only works on a stand-in for the desktop and must leave the real taskbar alone.
pub(crate) fn only_tried() -> bool {
    std::env::var_os("LITE_ENGINE_DESKTOP").is_some()
}

/// The file of a running program.
pub(crate) fn process_file(process: u32) -> Option<String> {
    let (mut path, mut length) = (vec![0u16; 1024], 1024);
    unsafe {
        let handle = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?);
        QueryFullProcessImageNameW(*handle, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length).ok()?;
    }
    Some(String::from_utf16_lossy(&path[..length as usize]))
}

/// The number that tells versions of Windows 10 and 11 apart.
fn build() -> u32 {
    static BUILD: OnceLock<u32> = OnceLock::new();
    *BUILD.get_or_init(|| {
        let place = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
        let (mut text, mut size) = ([0u16; 16], 32);
        let into = Some(text.as_mut_ptr().cast());
        let known = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, place, w!("CurrentBuildNumber"), RRF_RT_REG_SZ, None, into, Some(&mut size)) };
        let text = String::from_utf16_lossy(&text);
        known.is_ok().then(|| text.trim_end_matches('\0').parse().ok()).flatten().unwrap_or(0)
    })
}

/// Its taskbar is another program than the one of Windows 10.
pub fn is_windows_11() -> bool {
    build() >= 22000
}

fn number(place: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut value, mut size) = (0u32, 4);
    let into = Some((&raw mut value).cast());
    unsafe { RegGetValueW(HKEY_CURRENT_USER, place, name, RRF_RT_REG_DWORD, None, into, Some(&mut size)) }.is_ok().then_some(value)
}

/// Whether Windows itself, with its taskbar, is light.
pub(crate) fn is_light() -> bool {
    number(w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), w!("SystemUsesLightTheme")) == Some(1)
}

/// The accent colour of Windows.
pub(crate) fn accent() -> u32 {
    let [r, g, b, _] = number(w!("Software\\Microsoft\\Windows\\DWM"), w!("AccentColor")).unwrap_or(0x00D4_7800).to_le_bytes();
    u32::from_be_bytes([0, r, g, b])
}

pub(crate) fn scale(window: HWND) -> f32 {
    unsafe { GetDpiForWindow(window) }.max(96) as f32 / 96.0
}
