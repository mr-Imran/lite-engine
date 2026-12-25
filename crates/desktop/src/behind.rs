//! The place between the wallpaper of Windows and the icons.
//!
//! The Explorer has a window for the icons, and makes one for the wallpaper when it is asked to.
//! A window of ours becomes a child there. Which window is the right one depends on the version of
//! Windows, so it is found by looking at how they lie and not by a version number.

use windows::core::{w, Result, BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Asks the Explorer to give the wallpaper a window of its own. Not in any documentation, but it is
/// what Windows itself does for the slide show since Windows 8.
const PART: u32 = 0x052C;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    parent: isize,
    /// Ours goes directly below this one, if it is in the same parent.
    icons: Option<isize>,
}

fn child(parent: HWND, class: PCWSTR) -> Option<HWND> {
    unsafe { FindWindowExW(Some(parent), None, class, None) }.ok()
}

const ICONS: PCWSTR = w!("SHELLDLL_DefView");
const LAYER: PCWSTR = w!("WorkerW");

/// Finds the place. `None` while there is no Explorer.
pub fn find() -> Option<Place> {
    // Tests bring their own desktop, so that they can run while somebody works at the computer.
    let shell = HSTRING::from(std::env::var("LITE_ENGINE_DESKTOP").as_deref().unwrap_or("Progman"));
    let shell = unsafe { FindWindowW(&shell, None) }.ok()?;
    if let Some(place) = look(shell) {
        return Some(place);
    }
    // It answers when the windows are there. One that hangs must not take us along.
    let mut answer = 0;
    for how in [(0xD, 0), (0xD, 1)] {
        let _ = unsafe {
            SendMessageTimeoutW(shell, PART, WPARAM(how.0), LPARAM(how.1), SMTO_ABORTIFHUNG, 1000, Some(&mut answer))
        };
    }
    look(shell)
}

fn look(shell: HWND) -> Option<Place> {
    // Newer versions of Windows 11: icons and wallpaper are both inside the shell window.
    if let (Some(icons), Some(_)) = (child(shell, ICONS), child(shell, LAYER)) {
        return Some(Place { parent: shell.0 as isize, icons: Some(icons.0 as isize) });
    }
    // Before that: the icons have moved to a window of their own, and the one after it is empty.
    struct Search {
        icons_before: bool,
        found: Option<HWND>,
    }
    unsafe extern "system" fn next(window: HWND, search: LPARAM) -> BOOL {
        let search = &mut *(search.0 as *mut Search);
        let mut class = [0; 16];
        let length = GetClassNameW(window, &mut class) as usize;
        let layer = class[..length] == *LAYER.as_wide();
        if search.icons_before && layer && child(window, ICONS).is_none() {
            search.found = Some(window);
            return false.into();
        }
        search.icons_before |= child(window, ICONS).is_some();
        true.into()
    }
    let mut search = Search { icons_before: false, found: None };
    let _ = unsafe { EnumWindows(Some(next), LPARAM(&raw mut search as isize)) };
    search.found.map(|window| Place { parent: window.0 as isize, icons: None })
}

impl Place {
    /// Another number means that the Explorer was started again.
    pub fn number(&self) -> isize {
        self.parent
    }

    /// The Explorer may have been restarted since.
    pub fn exists(&self) -> bool {
        unsafe { IsWindow(Some(HWND(self.parent as *mut _))) }.as_bool()
    }

    /// Moves a window of ours there, to `area` of the screen.
    pub fn put(&self, window: isize, area: &RECT) -> Result<()> {
        let (window, parent) = (HWND(window as *mut _), HWND(self.parent as *mut _));
        let mut corner = POINT { x: area.left, y: area.top };
        unsafe {
            if GetParent(window).unwrap_or_default() != parent {
                // Only a child stays there when the user asks for the desktop. And only one that is disabled
                // is never asked about the mouse: a window that merely says to be transparent can keep
                // Windows asking in circles, which costs half a core.
                let look = GetWindowLongPtrW(window, GWL_STYLE) & !(WS_POPUP.0 as isize) | (WS_CHILD | WS_DISABLED).0 as isize;
                SetWindowLongPtrW(window, GWL_STYLE, look);
                SetParent(window, Some(parent))?;
            }
            let _ = ScreenToClient(parent, &mut corner);
            let (wide, high) = (area.right - area.left, area.bottom - area.top);
            let after = self.icons.map(|icons| HWND(icons as *mut _));
            let how = SWP_NOACTIVATE | SWP_SHOWWINDOW;
            SetWindowPos(window, Some(after.unwrap_or(HWND_TOP)), corner.x, corner.y, wide, high, how)
        }
    }
}
