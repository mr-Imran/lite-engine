//! The screens, with names that stay the same after a restart or another cable.

use std::mem::size_of;
use windows::core::BOOL;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    /// Made of the maker, the model and the socket. This is what settings are kept under.
    pub name: String,
    /// For people, such as `DELL U2720Q`.
    pub title: String,
    pub handle: isize,
    /// What Windows calls it at the moment, such as `DISPLAY1`.
    pub output: String,
    pub area: RECT,
    /// Without the taskbar.
    pub work: RECT,
    pub main: bool,
    pub scale: f32,
}

impl Screen {
    /// Its width and height in pixels.
    pub fn shape(&self) -> (u32, u32) {
        ((self.area.right - self.area.left).max(1) as u32, (self.area.bottom - self.area.top).max(1) as u32)
    }
}

fn text(letters: &[u16]) -> String {
    let end = letters.iter().position(|letter| *letter == 0).unwrap_or(letters.len());
    String::from_utf16_lossy(&letters[..end])
}

/// For every output of Windows, such as `\\.\DISPLAY1`: the lasting name and the title.
fn names() -> Vec<(String, String, String)> {
    let mut paths = Vec::new();
    loop {
        let (mut ways, mut modes) = (0, 0);
        if unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut ways, &mut modes) } != ERROR_SUCCESS {
            return Vec::new();
        }
        paths.resize(ways as usize, DISPLAYCONFIG_PATH_INFO::default());
        let mut about = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
        let (into, more) = (paths.as_mut_ptr(), about.as_mut_ptr());
        match unsafe { QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut ways, into, &mut modes, more, None) } {
            ERROR_SUCCESS => {
                paths.truncate(ways as usize);
                break;
            }
            // A screen was plugged in just now.
            ERROR_INSUFFICIENT_BUFFER => {}
            _ => return Vec::new(),
        }
    }
    paths.iter().filter_map(name).collect()
}

fn name(path: &DISPLAYCONFIG_PATH_INFO) -> Option<(String, String, String)> {
    let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
            size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
            adapterId: path.sourceInfo.adapterId,
            id: path.sourceInfo.id,
        },
        ..Default::default()
    };
    let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
            adapterId: path.targetInfo.adapterId,
            id: path.targetInfo.id,
        },
        ..Default::default()
    };
    let known = unsafe {
        DisplayConfigGetDeviceInfo(&mut source.header) == 0 && DisplayConfigGetDeviceInfo(&mut target.header) == 0
    };
    known.then(|| {
        let lasting = short(&text(&target.monitorDevicePath));
        (text(&source.viewGdiDeviceName), lasting, text(&target.monitorFriendlyDeviceName))
    })
}

/// `\\?\DISPLAY#DEL41A0#5&2f1&0&UID4353#{e6f0…}` without what is the same for all.
fn short(path: &str) -> String {
    let parts: Vec<&str> = path.split('#').collect();
    if parts.len() >= 3 { format!("{}/{}", parts[1], parts[2]).to_lowercase() } else { path.to_lowercase() }
}

/// All screens from left to right.
pub fn screens() -> Vec<Screen> {
    unsafe extern "system" fn found(handle: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        (*(list.0 as *mut Vec<HMONITOR>)).push(handle);
        true.into()
    }
    let mut handles: Vec<HMONITOR> = Vec::new();
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(found), LPARAM(&raw mut handles as isize)) };
    let names = names();
    let mut screens: Vec<Screen> = handles.into_iter().filter_map(|handle| screen(handle, &names)).collect();
    screens.sort_by_key(|screen| (screen.area.left, screen.area.top));
    screens
}

fn screen(handle: HMONITOR, names: &[(String, String, String)]) -> Option<Screen> {
    let mut about = MONITORINFOEXW::default();
    about.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if !unsafe { GetMonitorInfoW(handle, (&raw mut about).cast()) }.as_bool() {
        return None;
    }
    let output = text(&about.szDevice);
    let known = names.iter().find(|(name, ..)| *name == output);
    let (name, title) = known.map_or_else(|| (output.to_lowercase(), String::new()), |(_, name, title)| (name.clone(), title.clone()));
    let (mut dpi, mut other) = (96, 96);
    let _ = unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi, &mut other) };
    Some(Screen {
        name,
        title: if title.is_empty() { output.trim_start_matches(r"\\.\").to_owned() } else { title },
        handle: handle.0 as isize,
        output: output.trim_start_matches(r"\\.\").to_owned(),
        area: about.monitorInfo.rcMonitor,
        work: about.monitorInfo.rcWork,
        main: about.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        scale: dpi as f32 / 96.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_keeps_the_model_and_the_socket() {
        let path = r"\\?\DISPLAY#DEL41A0#5&2f1abc&0&UID4353#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
        assert_eq!(short(path), "del41a0/5&2f1abc&0&uid4353");
        assert_eq!(short("Odd"), "odd");
    }

    #[test]
    fn the_screens_of_this_computer_can_be_told_apart() {
        let screens = screens();
        let mut names: Vec<&str> = screens.iter().map(|screen| screen.name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), screens.len());
        assert!(screens.is_empty() || screens.iter().filter(|screen| screen.main).count() == 1);
        assert!(screens.iter().all(|screen| screen.scale >= 1.0 && screen.area.right > screen.area.left));
    }
}
