//! The icon next to the clock, and its menu.

use lite_desktop::talk::Doing;
use std::mem::size_of;
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// What a click on the icon and the key for it send. They are only in a header of the SDK.
pub(crate) const SELECT: u32 = WM_USER;
pub(crate) const KEY_SELECT: u32 = WM_USER + 1;

pub(crate) struct Tray {
    about: NOTIFYICONDATAW,
}

/// Shows the menu on its own, so that the rest can go on working while it is open.
pub(crate) struct Menu(HWND);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    Open,
    Load,
    Next,
    Back,
    Pause,
    Quit,
}

fn fill(room: &mut [u16], text: &str) {
    let letters = text.encode_utf16().take(room.len() - 1).chain([0]);
    room.iter_mut().zip(letters).for_each(|(place, letter)| *place = letter);
}

impl Tray {
    /// Clicks on it come to `window` as `message`.
    pub(crate) fn new(window: HWND, message: u32) -> Self {
        let mut about = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: window,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: message,
            hIcon: icon(),
            ..Default::default()
        };
        fill(&mut about.szTip, "Lite Engine");
        let tray = Self { about };
        tray.appear();
        tray
    }

    /// Also after the Explorer has been started again.
    pub(crate) fn appear(&self) {
        let mut about = self.about;
        about.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        unsafe {
            if Shell_NotifyIconW(NIM_ADD, &self.about).as_bool() {
                let _ = Shell_NotifyIconW(NIM_SETVERSION, &about);
            }
        }
    }

    /// Tells the user something that they should know.
    pub(crate) fn tell(&self, title: &str, text: &str) {
        let mut about = self.about;
        about.uFlags = NIF_INFO | NIF_SHOWTIP;
        about.dwInfoFlags = NIIF_WARNING | NIIF_RESPECT_QUIET_TIME;
        fill(&mut about.szInfoTitle, title);
        fill(&mut about.szInfo, text);
        let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &about) };
    }

    pub(crate) fn for_menu(&self) -> Menu {
        Menu(self.about.hWnd)
    }
}

impl Menu {
    pub(crate) fn menu(&self, at: POINT, doing: Doing, turns: bool, load: bool) -> Option<Choice> {
        self.ask(at, doing, turns, load).ok().flatten()
    }

    fn ask(&self, at: POINT, doing: Doing, turns: bool, load: bool) -> Result<Option<Choice>> {
        let entries = [
            (Choice::Open, "Open Lite Engine", true),
            (Choice::Load, "Show computer load", load),
            (Choice::Pause, if doing.paused { "Go on" } else { "Pause" }, doing.shows || doing.paused),
            (Choice::Next, "Next wallpaper", turns),
            (Choice::Back, "Previous wallpaper", turns),
            (Choice::Quit, "Quit", true),
        ];
        unsafe {
            let menu = CreatePopupMenu()?;
            for (index, (choice, text, works)) in entries.iter().enumerate() {
                if matches!(choice, Choice::Pause | Choice::Quit) {
                    AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())?;
                }
                let how = if *works { MF_STRING } else { MF_STRING | MF_GRAYED };
                AppendMenuW(menu, how, index + 1, &HSTRING::from(*text))?;
            }
            let _ = SetMenuDefaultItem(menu, 1, 0);
            // Without this the menu would stay when one clicks beside it.
            let _ = SetForegroundWindow(self.0);
            let how = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
            let chosen = TrackPopupMenuEx(menu, how.0, at.x, at.y, self.0, None);
            let _ = DestroyMenu(menu);
            Ok(entries.get((chosen.0 as usize).wrapping_sub(1)).map(|(choice, ..)| *choice))
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &self.about) };
    }
}

/// Our own icon in the size for this place, or the one of Windows for any program.
fn icon() -> HICON {
    unsafe {
        let own = GetModuleHandleW(None).and_then(|module| {
            let size = GetSystemMetrics(SM_CXSMICON);
            // Icon number 1 of the program.
            #[allow(clippy::manual_dangling_ptr)]
            let first = PCWSTR(1 as *const u16);
            LoadImageW(Some(module.into()), first, IMAGE_ICON, size, size, LR_DEFAULTCOLOR).map(|icon| HICON(icon.0))
        });
        own.or_else(|_| LoadIconW(None, IDI_APPLICATION)).unwrap_or_default()
    }
}

/// By this name Windows knows which windows and messages belong together.
pub(crate) const APP: PCWSTR = w!("Imran.LiteEngine");
