//! The taskbar options that belong to Windows itself (search box, button size, auto-hide, ...) and
//! what Windows tells about the program buttons.

use crate::win::is_windows_11;
use crate::win::{only_tried, to_wide};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::ffi::c_void;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD, RRF_RT_REG_DWORD,
};
use windows::Win32::System::Variant::{VARIANT, VT_DISPATCH};
use windows::Win32::UI::Accessibility::{
    AccessibleChildren, AccessibleObjectFromWindow, IAccessible, ROLE_SYSTEM_WHITESPACE,
};
use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, ABS_ALWAYSONTOP, ABS_AUTOHIDE, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetParent, GetWindowRect, SendMessageTimeoutW, HWND_BROADCAST, OBJID_CLIENT,
    SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
};

const ADVANCED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const THEME: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const SEARCH: &str = r"Software\Microsoft\Windows\CurrentVersion\Search";
const BACKUP: &str = "taskbar-windows.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowsOption {
    Search,
    Combine,
    SmallIcons,
    TaskView,
    Seconds,
    Alignment,
    AutoHide,
    /// 1 is a light taskbar with black text, 0 a dark one with white text.
    LightBar,
    AllScreens,
}

impl WindowsOption {
    pub const ALL: [Self; 9] = [
        Self::Search,
        Self::Combine,
        Self::SmallIcons,
        Self::TaskView,
        Self::Seconds,
        Self::Alignment,
        Self::AutoHide,
        Self::LightBar,
        Self::AllScreens,
    ];

    /// Registry key, value name, and what Windows uses while the value is missing.
    fn place(self) -> (&'static str, &'static str, u32) {
        match self {
            Self::Search => (SEARCH, "SearchboxTaskbarMode", 2),
            Self::Combine => (ADVANCED, "TaskbarGlomLevel", 0),
            Self::SmallIcons => (ADVANCED, "TaskbarSmallIcons", 0),
            Self::TaskView => (ADVANCED, "ShowTaskViewButton", 1),
            Self::Seconds => (ADVANCED, "ShowSecondsInSystemClock", 0),
            Self::Alignment => (ADVANCED, "TaskbarAl", 1),
            Self::AutoHide => ("", "AutoHide", 0),
            Self::LightBar => (THEME, "SystemUsesLightTheme", 0),
            Self::AllScreens => (ADVANCED, "MMTaskbarEnabled", 1),
        }
    }

    /// Windows 11 dropped the small icons and brought the alignment.
    pub fn available(self) -> bool {
        match self {
            Self::SmallIcons => !is_windows_11(),
            Self::Alignment => is_windows_11(),
            _ => true,
        }
    }

    /// What Windows uses now.
    pub(crate) fn current(self) -> u32 {
        WindowsTaskbar { root: String::new(), backup: PathBuf::new() }.get(self)
    }

    /// The value after this one when the user steps through the choices.
    pub fn next(self, value: u32) -> u32 {
        let choices = if matches!(self, Self::Search | Self::Combine) { 3 } else { 2 };
        (value + 1) % choices
    }
}

/// Reads and changes the options. What an option was before the first change is kept in a file, so
/// everything can be put back.
pub struct WindowsTaskbar {
    /// Goes before every registry key; empty except in tests and development copies.
    root: String,
    backup: PathBuf,
}

impl WindowsTaskbar {
    pub fn new(directory: &Path) -> Self {
        let root = if only_tried() { r"Software\LiteEngineTest\tried\".into() } else { String::new() };
        Self { root, backup: directory.join(BACKUP) }
    }

    fn live(&self) -> bool {
        self.root.is_empty()
    }

    pub fn get(&self, option: WindowsOption) -> u32 {
        if option == WindowsOption::AutoHide && self.live() {
            return u32::from(auto_hide());
        }
        self.stored(option).unwrap_or(option.place().2)
    }

    fn stored(&self, option: WindowsOption) -> Option<u32> {
        let (key, name, _) = option.place();
        let (key, name) = (to_wide(&format!("{}{key}", self.root)), to_wide(name));
        let mut value = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                PCWSTR(key.as_ptr()),
                PCWSTR(name.as_ptr()),
                RRF_RT_REG_DWORD,
                None,
                Some((&mut value as *mut u32).cast()),
                Some(&mut size),
            )
        };
        status.is_ok().then_some(value)
    }

    fn store(&self, option: WindowsOption, value: Option<u32>) -> io::Result<()> {
        if option == WindowsOption::AutoHide && self.live() {
            set_auto_hide(value == Some(1));
            return Ok(());
        }
        let (key, name, _) = option.place();
        let (key, name) = (to_wide(&format!("{}{key}", self.root)), to_wide(name));
        let (key, name) = (PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr()));
        let status = match value {
            Some(value) => unsafe {
                RegSetKeyValueW(HKEY_CURRENT_USER, key, name, REG_DWORD.0, Some((&value as *const u32).cast()), 4)
            },
            None => match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, name) } {
                ERROR_FILE_NOT_FOUND => Default::default(),
                status => status,
            },
        };
        status.ok().map_err(io::Error::from)
    }

    /// The values from before the first change; `None` inside for one that did not exist.
    fn originals(&self) -> Vec<(WindowsOption, Option<u32>)> {
        let saved = std::fs::read_to_string(&self.backup).ok();
        let Some(saved) = saved.and_then(|text| serde_json::from_str::<Map<String, Value>>(&text).ok()) else {
            return Vec::new();
        };
        WindowsOption::ALL
            .into_iter()
            .filter_map(|option| {
                let value = saved.get(option.place().1)?;
                Some((option, value.as_u64().map(|value| value as u32)))
            })
            .collect()
    }

    pub fn changed(&self) -> bool {
        self.originals().into_iter().any(|(option, value)| self.get(option) != value.unwrap_or(option.place().2))
    }

    pub fn set(&self, option: WindowsOption, value: u32) -> io::Result<()> {
        let mut originals = self.originals();
        if !originals.iter().any(|(known, _)| *known == option) {
            let before = if option == WindowsOption::AutoHide { Some(self.get(option)) } else { self.stored(option) };
            originals.push((option, before));
            let saved = originals.into_iter().map(|(option, value)| (option.place().1.to_string(), Value::from(value)));
            let saved = serde_json::to_string_pretty(&saved.collect::<Map<_, _>>())?;
            // Without this note there would be no way back, so it has to succeed first.
            lite_core::store::replace(&self.backup, saved.as_bytes())?;
        }
        self.store(option, Some(value))?;
        self.announce();
        Ok(())
    }

    /// Puts every option back to what it was before the first change.
    pub fn undo(&self) -> io::Result<()> {
        for (option, value) in self.originals() {
            self.store(option, value)?;
        }
        self.announce();
        let _ = std::fs::remove_file(&self.backup);
        Ok(())
    }

    /// Tells the taskbar to read its options again.
    fn announce(&self) {
        if self.live() {
            // Asks every window, and some take their time.
            std::thread::spawn(|| {
                for what in [w!("TraySettings"), w!("ImmersiveColorSet")] {
                    let what = LPARAM(what.as_ptr() as isize);
                    unsafe {
                        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), what, SMTO_ABORTIFHUNG, 300, None);
                    }
                }
            });
        }
    }
}

fn app_bar() -> APPBARDATA {
    APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.unwrap_or_default(),
        ..Default::default()
    }
}

pub(crate) fn auto_hide() -> bool {
    let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut app_bar()) };
    state as u32 & ABS_AUTOHIDE != 0
}

fn set_auto_hide(on: bool) {
    let mut bar = app_bar();
    bar.lParam = LPARAM(if on { ABS_AUTOHIDE | ABS_ALWAYSONTOP } else { ABS_ALWAYSONTOP } as isize);
    unsafe {
        SHAppBarMessage(ABM_SETSTATE, &mut bar);
    }
}

/// Where the program buttons of a taskbar are.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Buttons {
    pub(crate) list: HWND,
    /// The strip between the search box and the clock.
    pub(crate) strip: RECT,
    pub(crate) list_left: i32,
    pub(crate) first: i32,
    pub(crate) last: i32,
    pub(crate) count: i32,
}

impl Buttons {
    /// The same buttons where they are now; `None` once there are more or fewer of them.
    fn now(&self) -> Option<Self> {
        unsafe {
            let (mut strip, mut area) = (RECT::default(), RECT::default());
            GetWindowRect(GetParent(self.list).ok()?, &mut strip).ok()?;
            GetWindowRect(self.list, &mut area).ok()?;
            if strip != self.strip || button_bar(self.list)?.accChildCount().ok()? != self.count {
                return None;
            }
            let by = area.left - self.list_left;
            Some(Self { list_left: area.left, first: self.first + by, last: self.last + by, ..*self })
        }
    }
}

/// Asking for every button takes Explorer some milliseconds, so the number of buttons decides most
/// of the time. Button widths also change on their own, but rarely.
#[derive(Default)]
pub(crate) struct ButtonCache {
    bars: HashMap<isize, (Instant, Buttons)>,
}

impl ButtonCache {
    pub(crate) fn read(&mut self, bar: HWND) -> Option<Buttons> {
        let key = bar.0 as isize;
        if let Some((at, known)) = self.bars.get(&key) {
            if at.elapsed() < Duration::from_secs(3) {
                if let Some(now) = known.now() {
                    return Some(now);
                }
            }
        }
        let fresh = find_buttons(bar)?;
        self.bars.insert(key, (Instant::now(), fresh));
        Some(fresh)
    }
}

fn find_buttons(bar: HWND) -> Option<Buttons> {
    unsafe {
        let list = button_list(bar)?;
        let strip_window = GetParent(list).ok()?;
        let (mut strip, mut area) = (RECT::default(), RECT::default());
        GetWindowRect(strip_window, &mut strip).ok()?;
        GetWindowRect(list, &mut area).ok()?;
        let (first, last, count) = button_extent(list)?;
        Some(Buttons { list, strip, list_left: area.left, first, last, count })
    }
}

/// The button list as Windows describes it to screen readers.
unsafe fn button_bar(list: HWND) -> Option<IAccessible> {
    let mut found: *mut c_void = std::ptr::null_mut();
    AccessibleObjectFromWindow(list, OBJID_CLIENT.0 as u32, &IAccessible::IID, &mut found).ok()?;
    (!found.is_null()).then(|| IAccessible::from_raw(found))
}

/// Every button that can be seen, with its name if `named`, and how many entries there are.
unsafe fn buttons_of(list: HWND, named: bool) -> Option<(Vec<(RECT, String)>, i32)> {
    let bar = button_bar(list)?;
    let count = bar.accChildCount().ok()?;
    let mut children = vec![VARIANT::default(); count.clamp(0, 200) as usize];
    let mut got = 0;
    AccessibleChildren(&bar, 0, &mut children, &mut got).ok()?;
    let mut buttons = Vec::new();
    for (index, child) in children[..got as usize].iter().enumerate() {
        let (mut x, mut y, mut wide, mut high) = (0, 0, 0, 0);
        let itself = VARIANT::from(0i32);
        let button: Option<IAccessible> = (child.vt() == VT_DISPATCH)
            .then(|| windows::Win32::System::Com::IDispatch::try_from(child).ok().and_then(|found| found.cast().ok()))
            .flatten();
        let (button, which) = button.as_ref().map_or((&bar, child), |button| (button, &itself));
        let placed = button.accLocation(&mut x, &mut y, &mut wide, &mut high, which).is_ok();
        // The last entry is a blank that Windows keeps for the next button.
        let blank = || bar.get_accRole(child).is_ok_and(|role| u32::try_from(&role).ok() == Some(ROLE_SYSTEM_WHITESPACE));
        if placed && wide > 0 && high > 0 && !(index + 1 == got as usize && blank()) {
            let name = if named { button.get_accName(which).map(|name| name.to_string()).unwrap_or_default() } else { String::new() };
            buttons.push((RECT { left: x, top: y, right: x + wide, bottom: y + high }, name));
        }
    }
    Some((buttons, count))
}

/// Left edge of the first button, right edge of the last one, and how many there are.
unsafe fn button_extent(list: HWND) -> Option<(i32, i32, i32)> {
    let (buttons, count) = buttons_of(list, false)?;
    let first = buttons.iter().map(|(area, _)| area.left).min()?;
    let last = buttons.iter().map(|(area, _)| area.right).max()?;
    Some((first, last, count))
}

/// The window with the program buttons of a taskbar.
pub(crate) fn button_list(bar: HWND) -> Option<HWND> {
    unsafe {
        let child = |parent: HWND, class: PCWSTR| FindWindowExW(Some(parent), None, class, None).ok();
        let strip = match child(bar, w!("ReBarWindow32")) {
            Some(rebar) => child(rebar, w!("MSTaskSwWClass"))?,
            None => child(bar, w!("WorkerW"))?,
        };
        child(strip, w!("MSTaskListWClass"))
    }
}

/// Places and names of the program buttons, as Windows describes them to screen readers.
pub(crate) fn named_buttons(list: HWND) -> Vec<(RECT, String)> {
    unsafe { buttons_of(list, true) }.map(|(buttons, _)| buttons).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::RegDeleteTreeW;

    #[test]
    fn options_change_and_go_back_to_exactly_what_they_were() {
        let name = format!("t{}", std::process::id());
        let directory = std::env::temp_dir().join(format!("lite-engine-taskbar-{name}"));
        std::fs::create_dir_all(&directory).unwrap();
        let bar = WindowsTaskbar {
            root: format!(r"Software\LiteEngineTest\{name}\"),
            backup: directory.join(BACKUP),
        };
        // One option exists before, the others do not.
        bar.store(WindowsOption::Search, Some(1)).unwrap();
        assert_eq!((bar.get(WindowsOption::Search), bar.get(WindowsOption::TaskView)), (1, 1));
        assert!(!bar.changed());

        for (option, value) in [(WindowsOption::Search, 0), (WindowsOption::Search, 2), (WindowsOption::TaskView, 0), (WindowsOption::AutoHide, 1)] {
            bar.set(option, value).unwrap();
            assert_eq!(bar.get(option), value);
        }
        assert!(bar.changed());
        bar.undo().unwrap();
        assert_eq!(bar.stored(WindowsOption::Search), Some(1), "the first value counts, not the one in between");
        assert_eq!(bar.stored(WindowsOption::TaskView), None);
        assert!(!bar.changed() && !bar.backup.exists());

        let key = to_wide(&format!(r"Software\LiteEngineTest\{name}"));
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr())) };
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn stepping_through_the_choices_comes_back_to_the_first() {
        for option in WindowsOption::ALL {
            let mut value = 0;
            for _ in 0..6 {
                value = option.next(value);
            }
            assert_eq!(value, 0, "{option:?}");
        }
    }

    /// Reads the taskbar of this PC and changes nothing. Run by hand with `--ignored`.
    #[test]
    #[ignore]
    fn shows_the_buttons_of_this_taskbar() {
        let _com = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
        for bar in crate::bars::taskbars() {
            let begin = std::time::Instant::now();
            let found = find_buttons(bar.window);
            println!("{:?} in {:?}: {found:?}", bar.rect, begin.elapsed());
        }
    }
}
