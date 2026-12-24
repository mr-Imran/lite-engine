//! Which programs belong in the dock: the ones pinned to the Windows taskbar, the ones the user keeps
//! in the dock, and the ones with an open window, grouped the way Windows groups them.

use super::badges::{owner, Badge, Badges};
use super::icons::{self, Icon};
use crate::win::to_wide;
use super::fit::{Choice, Kept};
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{w, Interface, GUID, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, PROPERTYKEY};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToStringAlloc};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::{
    IShellItem, IShellItem2, SHCreateItemFromIDList, SHCreateItemFromParsingName, SIGDN, SIGDN_DESKTOPABSOLUTEPARSING,
    SIGDN_NORMALDISPLAY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindow, GetWindowLongPtrW, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    GWL_EXSTYLE, GW_OWNER, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

const TASKBAND: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband");
/// Programs without a shortcut of their own are found by this name.
const PROGRAMS: &str = r"shell:AppsFolder\";
const BIN: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";

const fn app_property(pid: u32) -> PROPERTYKEY {
    PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid }
}
const RELAUNCH_COMMAND: PROPERTYKEY = app_property(2);
const RELAUNCH_ICON: PROPERTYKEY = app_property(3);
const RELAUNCH_NAME: PROPERTYKEY = app_property(4);
const APP_ID: PROPERTYKEY = app_property(5);
const FILE_DESCRIPTION: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0x0CEF7D53_FA64_11D1_A203_0000F81FEDEE), pid: 3 };

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Window {
    pub(crate) handle: isize,
    pub(crate) title: String,
}

#[derive(Clone, Debug)]
pub(crate) struct App {
    pub(crate) id: String,
    pub(crate) name: String,
    /// What starts it: a file, a name in the list of programs, or a command line.
    pub(crate) open: String,
    pub(crate) icon: Arc<Icon>,
    /// Stays in the dock without an open window.
    pub(crate) kept: bool,
    pub(crate) pinned_in_windows: bool,
    pub(crate) windows: Vec<Window>,
    pub(crate) badge: Option<Arc<Badge>>,
}

impl PartialEq for App {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.name == other.name
            && self.icon.id == other.icon.id
            && (self.kept, self.pinned_in_windows) == (other.kept, other.pinned_in_windows)
            && self.windows == other.windows
            && self.badge.as_ref().map(|badge| badge.id) == other.badge.as_ref().map(|badge| badge.id)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Found {
    pub(crate) apps: Vec<App>,
    pub(crate) bin: Option<App>,
}

unsafe fn take(text: PWSTR) -> Option<String> {
    let found = (!text.is_null()).then(|| text.to_string().ok()).flatten();
    CoTaskMemFree(Some(text.0.cast()));
    found.filter(|text| !text.is_empty())
}

/// Windows' own answer to "which button does this belong to". The interface is not documented but
/// has been the same since Windows 8; without it the property or the program file decides.
struct Resolver(windows::core::IUnknown);

impl Resolver {
    fn new() -> Option<Self> {
        const CLASS: GUID = GUID::from_u128(0x660B90C8_73A9_4B58_8CAE_355B7F55341B);
        const WANTED: GUID = GUID::from_u128(0xDE25675A_72DE_44B4_9373_05170450C140);
        unsafe {
            let object: windows::core::IUnknown = CoCreateInstance(&CLASS, None, CLSCTX_INPROC_SERVER).ok()?;
            let mut found = std::ptr::null_mut();
            object.query(&WANTED, &mut found).ok().ok()?;
            (!found.is_null()).then(|| Self(windows::core::IUnknown::from_raw(found)))
        }
    }

    unsafe fn method(&self, index: usize) -> *const c_void {
        let table = *self.0.as_raw().cast::<*const *const c_void>();
        *table.add(index)
    }

    fn of_shortcut(&self, item: &IShellItem) -> Option<String> {
        type Method = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut PWSTR) -> HRESULT;
        unsafe {
            let call: Method = std::mem::transmute(self.method(3));
            let mut id = PWSTR::null();
            call(self.0.as_raw(), item.as_raw(), &mut id).ok().ok()?;
            take(id)
        }
    }

    fn of_window(&self, window: HWND) -> Option<String> {
        type Method = unsafe extern "system" fn(*mut c_void, HWND, *mut PWSTR, *mut i32, *mut i32, *mut i32) -> HRESULT;
        unsafe {
            let call: Method = std::mem::transmute(self.method(5));
            let (mut id, mut a, mut b, mut c) = (PWSTR::null(), 0, 0, 0);
            call(self.0.as_raw(), window, &mut id, &mut a, &mut b, &mut c).ok().ok()?;
            take(id)
        }
    }
}

fn registry_number(name: PCWSTR) -> u32 {
    let (mut value, mut size) = (0u32, 4u32);
    let into = Some((&mut value as *mut u32).cast());
    let _ = unsafe { RegGetValueW(HKEY_CURRENT_USER, TASKBAND, name, RRF_RT_REG_DWORD, None, into, Some(&mut size)) };
    value
}

/// The pinned entries in the order of the taskbar: `0, length, item list` each, 0xFF at the end.
fn pin_lists(data: &[u8]) -> Option<Vec<&[u8]>> {
    let (mut lists, mut at) = (Vec::new(), 0);
    while *data.get(at)? != 0xFF {
        let length = u32::from_le_bytes(data.get(at + 1..at + 5)?.try_into().ok()?) as usize;
        let list = data.get(at + 5..(at + 5).checked_add(length)?)?;
        // Windows will follow the lengths inside, so they have to be right.
        let mut inner = 0;
        loop {
            let step = usize::from(u16::from_le_bytes(list.get(inner..inner + 2)?.try_into().ok()?));
            match step {
                0 => break,
                1 => return None,
                _ => inner += step,
            }
        }
        lists.push(list);
        at += 5 + length;
    }
    Some(lists)
}

fn pinned_items() -> Vec<IShellItem> {
    let mut data = vec![0u8; 512 * 1024];
    let mut size = data.len() as u32;
    let into = Some(data.as_mut_ptr().cast());
    let read = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, TASKBAND, w!("Favorites"), RRF_RT_REG_BINARY, None, into, Some(&mut size))
    };
    if read.is_err() {
        return Vec::new();
    }
    data.truncate(size as usize);
    let lists = pin_lists(&data).unwrap_or_default();
    let item = |list: &&[u8]| {
        // Item lists have to begin at an even address.
        let mut aligned = vec![0u32; list.len().div_ceil(4)];
        unsafe {
            std::ptr::copy_nonoverlapping(list.as_ptr(), aligned.as_mut_ptr().cast::<u8>(), list.len());
            SHCreateItemFromIDList(aligned.as_ptr().cast::<ITEMIDLIST>()).ok()
        }
    };
    lists.iter().filter_map(item).collect()
}

fn item_name(item: &IShellItem, kind: SIGDN) -> Option<String> {
    unsafe { take(item.GetDisplayName(kind).ok()?) }
}

fn item_property(item: &IShellItem, key: &PROPERTYKEY) -> Option<String> {
    let item: IShellItem2 = item.cast().ok()?;
    unsafe { take(item.GetString(key).ok()?) }
}

fn named_item(name: &str) -> Option<IShellItem> {
    let name = to_wide(name);
    unsafe { SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None) }.ok()
}

fn without_ending(name: String) -> String {
    let short = name.len() > 4 && name.get(name.len() - 4..).is_some_and(|end| end.eq_ignore_ascii_case(".lnk"));
    if short { name[..name.len() - 4].into() } else { name }
}

struct WindowProperties(IPropertyStore);

impl WindowProperties {
    fn of(window: HWND) -> Option<Self> {
        unsafe { SHGetPropertyStoreForWindow(window) }.ok().map(Self)
    }

    fn get(&self, key: &PROPERTYKEY) -> Option<String> {
        unsafe {
            let mut value = self.0.GetValue(key).ok()?;
            let text = PropVariantToStringAlloc(&value).ok().and_then(|text| take(text));
            let _ = PropVariantClear(&mut value);
            text
        }
    }
}

fn class_of(window: HWND) -> String {
    let mut name = [0u16; 96];
    let length = unsafe { GetClassNameW(window, &mut name) }.max(0) as usize;
    String::from_utf16_lossy(&name[..length])
}

/// Whether Windows would give this window a button.
fn has_button(window: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(window).as_bool() {
            return false;
        }
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
        if style & WS_EX_APPWINDOW.0 == 0
            && (style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0
                || GetWindow(window, GW_OWNER).is_ok_and(|owner| !owner.0.is_null()))
        {
            return false;
        }
        // Windows of other desktops, and apps that Windows has put to sleep.
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4);
        cloaked == 0
            && !matches!(
                class_of(window).as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow"
            )
    }
}

fn open_windows() -> Vec<HWND> {
    unsafe extern "system" fn each(window: HWND, found: LPARAM) -> windows::core::BOOL {
        if has_button(window) {
            (*(found.0 as *mut Vec<HWND>)).push(window);
        }
        true.into()
    }
    let mut found: Vec<HWND> = Vec::new();
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut found as *mut Vec<HWND> as isize)) };
    found
}

fn title_of(window: HWND) -> String {
    let mut title = [0u16; 200];
    let length = unsafe { GetWindowTextW(window, &mut title) }.max(0) as usize;
    String::from_utf16_lossy(&title[..length])
}

/// Programs that only run others; the icon of the window says more than theirs.
fn runs_others(file: &Path) -> bool {
    let name = file.file_stem().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    matches!(name.as_str(), "java" | "javaw" | "python" | "pythonw" | "mmc" | "rundll32" | "mshta" | "wscript")
}

struct Pin {
    id: String,
    name: String,
    open: String,
    icon: Arc<Icon>,
}

struct Known {
    id: String,
    process: u32,
    since: Instant,
    settled: bool,
}

pub(crate) struct Scout {
    badges: Badges,
    resolver: Option<Resolver>,
    /// Icons are kept with at most this many pixels per side.
    side: u32,
    file: PathBuf,
    choice: Choice,
    pins: Vec<Pin>,
    pins_from: Option<u32>,
    windows: HashMap<isize, Known>,
    /// What is known about programs that are not pinned.
    running: HashMap<String, (String, String, Arc<Icon>)>,
    order: Vec<String>,
    bin: Option<(Instant, Arc<Icon>)>,
}

impl Scout {
    /// COM has to be ready on this thread.
    pub(crate) fn new(directory: &Path, side: u32) -> Self {
        let file = directory.join("dock.json");
        let choice = std::fs::read_to_string(&file).ok().and_then(|text| Choice::parse(&text));
        Self {
            resolver: Resolver::new(),
            side,
            file,
            choice: choice.unwrap_or_default(),
            pins: Vec::new(),
            pins_from: None,
            windows: HashMap::new(),
            running: HashMap::new(),
            order: Vec::new(),
            bin: None,
            badges: Badges::default(),
        }
    }

    pub(crate) fn look(&mut self) -> Found {
        let changes = registry_number(w!("FavoritesChanges"));
        if self.pins_from != Some(changes) {
            self.read_pins();
            self.pins_from = Some(changes);
        }
        let mut open: HashMap<String, Vec<Window>> = HashMap::new();
        let windows = open_windows();
        self.windows.retain(|handle, _| windows.iter().any(|window| window.0 as isize == *handle));
        for window in windows {
            let Some(id) = self.id_of(window) else {
                continue;
            };
            if !self.order.contains(&id) {
                self.order.push(id.clone());
            }
            open.entry(id).or_default().push(Window { handle: window.0 as isize, title: title_of(window) });
        }
        self.order.retain(|id| open.contains_key(id));
        for windows in open.values_mut() {
            // From the top of the screen downwards would change with every click.
            windows.sort_by_key(|window| window.handle);
        }

        let mut apps: Vec<App> = Vec::new();
        for pin in self.pins.iter().filter(|pin| !self.choice.removed.contains(&pin.id)) {
            apps.push(App {
                id: pin.id.clone(),
                name: pin.name.clone(),
                open: pin.open.clone(),
                icon: pin.icon.clone(),
                kept: true,
                pinned_in_windows: true,
                windows: open.remove(&pin.id).unwrap_or_default(),
                badge: None,
            });
        }
        for kept in self.choice.kept.clone() {
            if apps.iter().any(|app| app.id == kept.id) {
                continue;
            }
            let windows = open.remove(&kept.id).unwrap_or_default();
            let icon = self.kept_icon(&kept, windows.first());
            let (id, name, open) = (kept.id, kept.name, kept.open);
            apps.push(App { id, name, open, icon, kept: true, pinned_in_windows: false, windows, badge: None });
        }
        let order = self.choice.sort(&apps.iter().map(|app| app.id.clone()).collect::<Vec<_>>());
        apps.sort_by_key(|app| order.iter().position(|id| *id == app.id));
        for id in self.order.clone() {
            let Some(windows) = open.remove(&id) else {
                continue;
            };
            let (name, open, icon) = self.running(&id, &windows[0]);
            let pinned_in_windows = self.pins.iter().any(|pin| pin.id == id);
            apps.push(App { id, name, open, icon, kept: false, pinned_in_windows, windows, badge: None });
        }
        self.running.retain(|id, _| apps.iter().any(|app| app.id == *id));
        for (button, badge) in self.badges.look() {
            let programs = apps.iter().map(|app| (app.name.as_str(), app.windows.iter().any(|window| window.title == *button)));
            if let Some(index) = owner(button, programs) {
                apps[index].badge = Some(badge.clone());
            }
        }
        Found { apps, bin: self.bin() }
    }

    fn read_pins(&mut self) {
        let mut pins: Vec<Pin> = Vec::new();
        for item in pinned_items() {
            let Some(place) = item_name(&item, SIGDN_DESKTOPABSOLUTEPARSING) else {
                continue;
            };
            let shortcut = Path::new(&place).is_file();
            let own = item_property(&item, &APP_ID);
            let asked = || self.resolver.as_ref().filter(|_| shortcut).and_then(|resolver| resolver.of_shortcut(&item));
            let Some(id) = own.clone().or_else(asked).or_else(|| shortcut.then(|| place.clone())) else {
                continue;
            };
            let open = if shortcut { place } else { format!("{PROGRAMS}{id}") };
            let name = item_name(&item, SIGDN_NORMALDISPLAY).map(without_ending).unwrap_or_else(|| id.clone());
            let id = id.to_lowercase();
            // The entry of the taskbar knows less about an app than the list of programs does.
            let item = if shortcut { item } else { named_item(&open).unwrap_or(item) };
            let Some(icon) = icons::of_item(&item, self.side).or_else(|| self.plain_icon()) else {
                continue;
            };
            if !pins.iter().any(|pin| pin.id == id) {
                pins.push(Pin { id, name, open, icon });
            }
        }
        self.pins = pins;
    }

    /// What Windows shows for programs without an icon.
    fn plain_icon(&self) -> Option<Arc<Icon>> {
        icons::of_resource(r"C:\Windows\System32\imageres.dll,-15", self.side)
            .or_else(|| icons::of_resource(r"C:\Windows\explorer.exe,0", self.side))
            .or_else(|| Some(Icon::new(1, vec![128; 4])))
    }

    fn id_of(&mut self, window: HWND) -> Option<String> {
        let key = window.0 as isize;
        let mut process = 0;
        unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
        if let Some(known) = self.windows.get(&key) {
            // Programs often name themselves only after their window is there.
            if known.process == process && (known.settled || known.since.elapsed() < Duration::from_millis(700)) {
                return Some(known.id.clone());
            }
        }
        let id = self
            .resolver
            .as_ref()
            .and_then(|resolver| resolver.of_window(window))
            .or_else(|| WindowProperties::of(window).and_then(|properties| properties.get(&APP_ID)))
            .or_else(|| crate::win::process_file(process))?
            .to_lowercase();
        let since = self.windows.get(&key).filter(|known| known.process == process).map_or_else(Instant::now, |known| known.since);
        let settled = since.elapsed() > Duration::from_secs(6);
        self.windows.insert(key, Known { id: id.clone(), process, since, settled });
        Some(id)
    }

    fn kept_icon(&mut self, kept: &Kept, window: Option<&Window>) -> Arc<Icon> {
        if let Some((_, _, icon)) = self.running.get(&kept.id) {
            return icon.clone();
        }
        let icon = match window {
            Some(window) => self.running(&kept.id, window).2,
            None => {
                let file = first_word(&kept.open).0;
                icons::of_name(&format!("{PROGRAMS}{}", kept.id), self.side)
                    .or_else(|| icons::of_name(&file, self.side))
                    .or_else(|| self.plain_icon())
                    .unwrap_or_else(|| Icon::new(1, vec![128; 4]))
            }
        };
        self.running.insert(kept.id.clone(), (kept.name.clone(), kept.open.clone(), icon.clone()));
        icon
    }

    /// Name, how to open it, and icon of a program that is not pinned.
    fn running(&mut self, id: &str, window: &Window) -> (String, String, Arc<Icon>) {
        if let Some(known) = self.running.get(id) {
            return known.clone();
        }
        let handle = HWND(window.handle as *mut c_void);
        let mut process = 0;
        unsafe { GetWindowThreadProcessId(handle, Some(&mut process)) };
        let file = crate::win::process_file(process).unwrap_or_default();
        let listed = named_item(&format!("{PROGRAMS}{id}"));
        let own = WindowProperties::of(handle);
        let own = |key: &PROPERTYKEY| own.as_ref().and_then(|properties| properties.get(key));

        let relaunch = own(&RELAUNCH_COMMAND);
        let name = own(&RELAUNCH_NAME)
            .filter(|name| relaunch.is_some() && !name.starts_with('@'))
            .or_else(|| listed.as_ref().and_then(|item| item_name(item, SIGDN_NORMALDISPLAY)).map(without_ending))
            .or_else(|| named_item(&file).and_then(|item| item_property(&item, &FILE_DESCRIPTION)))
            .or_else(|| Some(window.title.clone()).filter(|title| !title.is_empty()))
            .unwrap_or_else(|| Path::new(&file).file_stem().unwrap_or_default().to_string_lossy().into_owned());
        let icon = own(&RELAUNCH_ICON)
            .and_then(|place| icons::of_resource(&place, self.side))
            .or_else(|| listed.as_ref().and_then(|item| icons::of_item(item, self.side)))
            .or_else(|| if runs_others(Path::new(&file)) { icons::of_window(handle, self.side) } else { None })
            .or_else(|| named_item(&file).and_then(|item| icons::of_item(&item, self.side)))
            .or_else(|| icons::of_window(handle, self.side))
            .or_else(|| self.plain_icon())
            .unwrap_or_else(|| Icon::new(1, vec![128; 4]));
        let open = relaunch.unwrap_or_else(|| if listed.is_some() { format!("{PROGRAMS}{id}") } else { file });
        let known = (name, open, icon);
        self.running.insert(id.to_string(), known.clone());
        known
    }

    fn bin(&mut self) -> Option<App> {
        // Its picture says whether it is empty.
        if self.bin.as_ref().is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(12)) {
            let icon = icons::of_name(BIN, self.side)?;
            let icon = match self.bin.take() {
                Some((_, before)) if before.pixels == icon.pixels => before,
                _ => icon,
            };
            self.bin = Some((Instant::now(), icon));
        }
        let (name, open) = ("Recycle Bin".into(), format!("shell:{BIN}"));
        let icon = self.bin.as_ref()?.1.clone();
        Some(App { id: "bin".into(), name, open, icon, kept: true, pinned_in_windows: false, windows: Vec::new(), badge: None })
    }

    pub(crate) fn keep(&mut self, app: &App) {
        let kept = Kept { id: app.id.clone(), name: app.name.clone(), open: app.open.clone() };
        self.choice.keep(kept, app.pinned_in_windows);
        self.save();
    }

    pub(crate) fn remove(&mut self, id: &str) {
        self.choice.remove(id, self.pins.iter().any(|pin| pin.id == id));
        self.save();
    }

    pub(crate) fn set_order(&mut self, order: Vec<String>) {
        self.choice.order = order;
        self.save();
    }

    fn save(&self) {
        let _ = lite_core::store::replace(&self.file, self.choice.text().as_bytes());
    }
}

/// Splits a command line into the program and the rest.
fn first_word(command: &str) -> (String, String) {
    let command = command.trim();
    if let Some((file, rest)) = command.strip_prefix('"').and_then(|rest| rest.split_once('"')) {
        return (file.into(), rest.trim().into());
    }
    // Without quotes a path may still have spaces in it.
    if command.starts_with("shell:") || Path::new(command).exists() {
        return (command.into(), String::new());
    }
    let (file, rest) = command.split_once(' ').unwrap_or((command, ""));
    (file.into(), rest.trim().into())
}

/// Starts a program without holding up the caller; some take seconds to answer.
pub(crate) fn open(what: &str) {
    let (file, rest) = first_word(what);
    if file.is_empty() {
        return;
    }
    let _ = std::thread::Builder::new().name("dock-open".into()).spawn(move || unsafe {
        use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW};
        use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
        let ready = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let (file, rest) = (to_wide(&file), to_wide(&rest));
        let mut about = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            // This thread ends at once, so Windows must be done by then.
            fMask: SEE_MASK_NOASYNC,
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(rest.as_ptr()),
            nShow: windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL.0,
            ..Default::default()
        };
        let _ = ShellExecuteExW(&mut about);
        if ready {
            CoUninitialize();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_are_read_only_when_they_are_complete() {
        let entry = |list: &[u8]| {
            let mut data = vec![0];
            data.extend((list.len() as u32).to_le_bytes());
            data.extend(list);
            data
        };
        let list = [4, 0, 0x1F, 0x50, 0, 0];
        let mut data = [entry(&list), entry(&list)].concat();
        data.push(0xFF);
        assert_eq!(pin_lists(&data).unwrap(), [&list[..], &list[..]]);
        assert_eq!(pin_lists(&[0xFF]).unwrap().len(), 0);
        assert!(pin_lists(&data[..data.len() - 1]).is_none(), "no end");
        assert!(pin_lists(&[]).is_none());
        // Lengths that point outside or stand still.
        for broken in [&[200, 0, 1, 1, 0, 0][..], &[1, 0, 0, 0], &[4, 0, 9, 9], &[]] {
            let mut data = entry(broken);
            data.push(0xFF);
            assert!(pin_lists(&data).is_none(), "{broken:?}");
        }
        assert!(pin_lists(&[0, 0xFF, 0xFF, 0xFF, 0xFF, 1]).is_none());
    }

    #[test]
    fn command_lines_fall_apart_into_program_and_rest() {
        let split = |text: &str| first_word(text);
        assert_eq!(split(r#""C:\Program Files\a.exe" --one "two three""#), (r"C:\Program Files\a.exe".into(), r#"--one "two three""#.into()));
        assert_eq!(split(r"C:\no\such\a.exe --one"), (r"C:\no\such\a.exe".into(), "--one".into()));
        assert_eq!(split(r"shell:AppsFolder\Some Id!App"), (r"shell:AppsFolder\Some Id!App".into(), String::new()));
        assert_eq!(without_ending("File Explorer.lnk".into()), "File Explorer");
        assert_eq!(without_ending("é.LNK".into()), "é");
    }

    /// Shows what would be in the dock of this PC. Run by hand with `--ignored`; changes nothing.
    #[test]
    #[ignore]
    fn shows_the_programs_of_this_pc() {
        let _com = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
        let begin = Instant::now();
        let mut scout = Scout::new(Path::new(r"C:\no\such\directory"), 128);
        let found = scout.look();
        println!("resolver {} first look {:?}", scout.resolver.is_some(), begin.elapsed());
        let begin = Instant::now();
        let again = scout.look();
        println!("second look {:?}, same {}", begin.elapsed(), again == found);
        for app in found.apps.iter().chain(&found.bin) {
            println!("{:<28} icon {:>3} kept {:<5} windows {} id {}", app.name.chars().take(26).collect::<String>(), app.icon.side, app.kept, app.windows.len(), app.id);
        }
        if let Ok(target) = std::env::var("DOCK_ICONS") {
            for (index, app) in found.apps.iter().chain(&found.bin).enumerate() {
                let head = [app.icon.side.to_le_bytes()].concat();
                std::fs::write(format!("{target}/{index:02}.icon"), [head, app.icon.pixels.clone()].concat()).unwrap();
            }
        }
    }
}
