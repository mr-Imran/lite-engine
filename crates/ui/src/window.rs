//! The window itself: turns messages of Windows into input and says when to paint.

use crate::area::Area;
use crate::colours::Colours;
use crate::paint::{Font, Paint};
use crate::ui::{icon, Clipboard, Cursor, Input, Key, Memory, Ui};
use std::cell::RefCell;
use std::path::PathBuf;
use windows::core::{Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, ScreenToClient, ValidateRect, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::Ime::{ImmGetContext, ImmReleaseContext, ImmSetCompositionWindow, CFS_POINT, COMPOSITIONFORM};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Height of the title at the top, and width of each of the three buttons in it.
pub const TITLE: f32 = 48.0;
pub const CAPTION: f32 = 46.0;
/// Messages from here on are for the content.
pub const OWN: u32 = WM_APP + 100;
/// A timer of the content has run out.
pub const TICK: u32 = WM_TIMER;

/// How large the window is at the beginning, and whether it can be made larger and smaller.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub size: (f32, f32),
    pub least: Option<(f32, f32)>,
}

/// What is in the window.
pub trait Content {
    fn colours(&self) -> Colours;
    fn frame(&mut self, ui: &mut Ui, area: Area);
    /// After a frame, when nothing is being painted: dialogs may be opened now. True for another one.
    fn after(&mut self, window: HWND, held: bool) -> bool;
    /// One of its own messages, from a thread of its. True if it has to be painted again.
    fn message(&mut self, message: u32, w: WPARAM, l: LPARAM) -> bool;
    fn files(&mut self, files: Vec<PathBuf>);
    /// Windows has changed its colours.
    fn colours_changed(&mut self);
}

struct Host {
    window: HWND,
    shape: Shape,
    paint: Option<Paint>,
    born: u64,
    memory: Memory,
    input: Input,
    content: Box<dyn Content>,
    colours: Colours,
    again: bool,
    /// The button in the title that the mouse is on, and the one that is held.
    caption: (Option<u32>, Option<u32>),
    active: bool,
}

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
}

struct Board(HWND);

impl Clipboard for Board {
    fn take(&self) -> Option<String> {
        unsafe {
            OpenClipboard(Some(self.0)).ok()?;
            let text = GetClipboardData(CF_UNICODETEXT.0.into()).ok().and_then(|data| {
                let data = HGLOBAL(data.0);
                let letters = GlobalLock(data) as *const u16;
                let text = (!letters.is_null()).then(|| PCWSTR(letters).to_string().ok()).flatten();
                let _ = GlobalUnlock(data);
                text
            });
            let _ = CloseClipboard();
            text
        }
    }

    fn put(&self, text: &str) {
        let letters: Vec<u16> = text.encode_utf16().chain([0]).collect();
        unsafe {
            if OpenClipboard(Some(self.0)).is_err() {
                return;
            }
            let _ = EmptyClipboard();
            if let Ok(room) = GlobalAlloc(GMEM_MOVEABLE, letters.len() * 2) {
                let into = GlobalLock(room) as *mut u16;
                if !into.is_null() {
                    into.copy_from_nonoverlapping(letters.as_ptr(), letters.len());
                    let _ = GlobalUnlock(room);
                    // It belongs to Windows from now on.
                    let _ = SetClipboardData(CF_UNICODETEXT.0.into(), Some(HANDLE(room.0)));
                }
            }
            let _ = CloseClipboard();
        }
    }
}

/// The clipboard for text fields of the window that is running.
pub fn clipboard() -> impl Clipboard {
    Board(HOST.with(|host| host.try_borrow().ok().and_then(|host| host.as_ref().map(|host| host.window))).unwrap_or_default())
}

fn scale(window: HWND) -> f32 {
    unsafe { GetDpiForWindow(window) }.max(96) as f32 / 96.0
}

fn size(window: HWND) -> (u32, u32) {
    let mut area = RECT::default();
    let _ = unsafe { GetClientRect(window, &mut area) };
    (area.right as u32, area.bottom as u32)
}

impl Host {
    fn frame(&mut self) {
        let _ = unsafe { ValidateRect(Some(self.window), None) };
        if unsafe { IsIconic(self.window) }.as_bool() || !unsafe { IsWindowVisible(self.window) }.as_bool() {
            self.again = false;
            return;
        }
        if self.paint.is_none() {
            self.born += 1;
            self.paint = Paint::new(self.window, size(self.window), scale(self.window), self.born).ok();
        }
        let Some(paint) = &mut self.paint else {
            return;
        };
        let _ = paint.resize(size(self.window), scale(self.window));
        let area = paint.area();
        let smooth = std::mem::take(&mut self.again);
        paint.begin(self.colours.back);
        let mut ui = Ui::new(paint, &self.colours, &mut self.memory, &self.input);
        self.content.frame(&mut ui, area);
        ui.finish();
        self.again = ui.again || ui.used;
        let cursor = ui.cursor;
        caption(&mut ui, area, &self.shape, self.caption, unsafe { IsZoomed(self.window) }.as_bool(), self.active);
        if self.paint.as_mut().is_some_and(|paint| paint.end(smooth).is_err()) {
            // The graphics chip was changed or its driver was started again.
            (self.paint, self.again) = (None, true);
        }
        let held = self.input.down;
        let input = &mut self.input;
        (input.pressed, input.released, input.right, input.twice, input.wheel) = (false, false, false, false, 0.0);
        input.keys.clear();
        input.text.clear();
        if input.mouse.is_some() {
            let name = match cursor {
                Cursor::Arrow => IDC_ARROW,
                Cursor::Hand => IDC_HAND,
                Cursor::Text => IDC_IBEAM,
            };
            unsafe { SetCursor(LoadCursorW(None, name).ok()) };
        }
        self.again |= self.content.after(self.window, held);
        let colours = self.content.colours();
        if colours != self.colours {
            (self.colours, self.again) = (colours, true);
            dark(self.window, !colours.light);
        }
    }

    /// The part of the title at a point of the window: a button, or something to pull the window by.
    fn hit(&self, x: f32, y: f32) -> u32 {
        let wide = self.paint.as_ref().map_or(0.0, |paint| paint.area().w);
        if y >= TITLE {
            return HTCLIENT;
        }
        if y < 36.0 {
            for (index, button) in buttons(&self.shape).enumerate() {
                let right = wide - index as f32 * CAPTION;
                if x < right && x >= right - CAPTION {
                    return button;
                }
            }
        }
        let used = self.memory.popup_open() || self.memory.nodes.iter().any(|node| node.area.has((x, y)));
        if used { HTCLIENT } else { HTCAPTION }
    }

    fn point(&self, l: LPARAM) -> (f32, f32) {
        let scale = scale(self.window);
        ((l.0 & 0xFFFF) as i16 as f32 / scale, (l.0 >> 16 & 0xFFFF) as i16 as f32 / scale)
    }
}

/// From the right to the left.
fn buttons(shape: &Shape) -> impl Iterator<Item = u32> {
    let changes = shape.least.is_some();
    [HTCLOSE, HTMAXBUTTON, HTMINBUTTON].into_iter().filter(move |button| changes || *button != HTMAXBUTTON)
}

fn caption(ui: &mut Ui, area: Area, shape: &Shape, (hover, held): (Option<u32>, Option<u32>), large: bool, active: bool) {
    let mut rest = Area { h: 36.0, ..area };
    let c = *ui.colours;
    for button in buttons(shape) {
        let sign = match button {
            HTCLOSE => icon::CLOSE,
            HTMINBUTTON => icon::SMALLER,
            _ if large => icon::NORMAL,
            _ => icon::LARGER,
        };
        let place = rest.cut_right(CAPTION);
        let red = button == HTCLOSE && hover == Some(button);
        if hover == Some(button) {
            let strong = if held == Some(button) { 0.7 } else { 1.0 };
            ui.paint.fill(&place, 0.0, if red { crate::colours::Colour::hex(0xC4_2B_1C) } else { c.field }.at(strong));
        }
        let front = if red { crate::colours::Colour::hex(0xFF_FF_FF) } else if active { c.text } else { c.dim };
        ui.paint.text(sign, &Font::ICON.sized(10.0), &place, front);
    }
}

fn dark(window: HWND, on: bool) {
    let on = windows::core::BOOL::from(on);
    let _ = unsafe { DwmSetWindowAttribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const on).cast(), 4) };
}

/// Nothing happens if a message comes while a dialog is open that was opened by the content.
fn with(work: impl FnOnce(&mut Host)) -> bool {
    HOST.with(|host| match host.try_borrow_mut() {
        Ok(mut host) => host.as_mut().map(work).is_some(),
        Err(_) => false,
    })
}

fn key(code: u32, ctrl: bool) -> Option<Key> {
    Some(match VIRTUAL_KEY(code as u16) {
        VK_TAB => Key::Tab,
        VK_RETURN => Key::Enter,
        VK_ESCAPE => Key::Escape,
        VK_LEFT => Key::Left,
        VK_RIGHT => Key::Right,
        VK_UP => Key::Up,
        VK_DOWN => Key::Down,
        VK_HOME => Key::Home,
        VK_END => Key::End,
        VK_PRIOR => Key::PageUp,
        VK_NEXT => Key::PageDown,
        VK_BACK => Key::Back,
        VK_DELETE => Key::Delete,
        VIRTUAL_KEY(code @ 0x41..=0x5A) if ctrl => Key::Letter((code as u8 as char).to_ascii_lowercase()),
        VIRTUAL_KEY(code @ 0x70..=0x7B) => Key::Function((code - 0x6F) as u8),
        _ => return None,
    })
}

fn pressed(code: VIRTUAL_KEY) -> bool {
    let state = unsafe { GetKeyState(code.0.into()) };
    state < 0
}

unsafe extern "system" fn answer(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // Half of a letter that needs two of them.
    thread_local!(static HALF: RefCell<Option<u16>> = const { RefCell::new(None) });
    let mut done = LRESULT(0);
    match message {
        WM_NCCALCSIZE if w.0 != 0 => {
            // The frame at the sides stays, for the shadow and for pulling; the title is ours.
            let area = &mut *(l.0 as *mut RECT);
            let top = area.top;
            DefWindowProcW(window, message, w, l);
            area.top = top;
            if IsZoomed(window).as_bool() {
                area.top += GetSystemMetrics(SM_CYSIZEFRAME) + GetSystemMetrics(SM_CXPADDEDBORDER);
            }
        }
        WM_NCHITTEST => {
            done = DefWindowProcW(window, message, w, l);
            if done.0 == HTCLIENT as isize {
                let mut point = POINT { x: (l.0 & 0xFFFF) as i16 as i32, y: (l.0 >> 16 & 0xFFFF) as i16 as i32 };
                let _ = ScreenToClient(window, &mut point);
                let scale = scale(window);
                let (x, y) = (point.x as f32 / scale, point.y as f32 / scale);
                with(|host| done = LRESULT(host.hit(x, y) as isize));
                if y < 5.0 && !IsZoomed(window).as_bool() {
                    done = LRESULT(HTTOP as isize);
                }
            }
        }
        WM_NCMOUSEMOVE | WM_NCMOUSELEAVE => {
            let on = if message == WM_NCMOUSEMOVE { button(w) } else { None };
            with(|host| {
                host.again |= host.caption.0 != on || host.input.mouse.is_some();
                (host.caption.0, host.input.mouse) = (on, None);
                if on.is_some() {
                    track(window, TME_LEAVE | TME_NONCLIENT);
                }
            });
            return DefWindowProcW(window, message, w, l);
        }
        WM_NCLBUTTONDOWN if button(w).is_some() => _ = with(|host| (host.caption.1, host.again) = (button(w), true)),
        WM_NCLBUTTONUP if button(w).is_some() => {
            let mut chosen = None;
            with(|host| (chosen, host.again) = (host.caption.1.take().filter(|held| button(w) == Some(*held)), true));
            let _ = match chosen {
                Some(HTCLOSE) => PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)),
                Some(HTMINBUTTON) => ShowWindow(window, SW_MINIMIZE).ok(),
                Some(_) => ShowWindow(window, if IsZoomed(window).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }).ok(),
                None => Ok(()),
            };
        }
        WM_NCACTIVATE => {
            with(|host| (host.active, host.again) = (w.0 != 0, true));
            return LRESULT(1);
        }
        WM_PAINT => {
            if !with(Host::frame) {
                let _ = ValidateRect(Some(window), None);
            }
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_SIZE => {
            with(|host| {
                if w.0 as u32 == SIZE_MINIMIZED {
                    host.paint.as_mut().map(Paint::rest);
                } else {
                    host.frame();
                }
            });
        }
        WM_DPICHANGED => {
            let area = &*(l.0 as *const RECT);
            let (wide, high) = (area.right - area.left, area.bottom - area.top);
            let _ = SetWindowPos(window, None, area.left, area.top, wide, high, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        WM_GETMINMAXINFO => {
            let about = &mut *(l.0 as *mut MINMAXINFO);
            let scale = scale(window);
            let mut least = (0.0, 0.0);
            with(|host| least = host.shape.least.unwrap_or_default());
            about.ptMinTrackSize = POINT { x: (least.0 * scale) as i32, y: (least.1 * scale) as i32 };
        }
        WM_MOUSEMOVE => {
            with(|host| {
                let point = host.point(l);
                if host.input.mouse.is_none() {
                    track(window, TME_LEAVE);
                }
                host.again |= host.input.mouse != Some(point);
                (host.input.mouse, host.caption.0) = (Some(point), None);
            });
        }
        WM_MOUSELEAVE => _ = with(|host| (host.input.mouse, host.again) = (None, true)),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_LBUTTONUP | WM_RBUTTONUP => {
            with(|host| {
                host.input.mouse = Some(host.point(l));
                host.input.shift = pressed(VK_SHIFT);
                match message {
                    WM_LBUTTONUP => {
                        (host.input.down, host.input.released) = (false, true);
                        let _ = ReleaseCapture();
                    }
                    WM_RBUTTONUP => host.input.right = true,
                    _ => {
                        (host.input.down, host.input.pressed) = (true, true);
                        host.input.twice = message == WM_LBUTTONDBLCLK;
                        SetCapture(window);
                    }
                }
                host.frame();
            });
        }
        WM_CAPTURECHANGED => _ = with(|host| {
            if std::mem::take(&mut host.input.down) {
                (host.input.released, host.input.mouse, host.again) = (true, None, true);
            }
        }),
        WM_MOUSEWHEEL => _ = with(|host| {
            host.input.wheel += (w.0 >> 16) as i16 as f32 / 120.0;
            host.again = true;
        }),
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let mut used = false;
            with(|host| {
                (host.input.shift, host.input.ctrl) = (pressed(VK_SHIFT), pressed(VK_CONTROL));
                if let Some(key) = key(w.0 as u32, host.input.ctrl && !pressed(VK_MENU)).filter(|_| message == WM_KEYDOWN) {
                    host.input.keys.push(key);
                    host.frame();
                    used = true;
                }
            });
            if !used {
                return DefWindowProcW(window, message, w, l);
            }
        }
        WM_CHAR => {
            let unit = w.0 as u16;
            let first = HALF.take();
            if (0xD800..0xDC00).contains(&unit) {
                HALF.set(Some(unit));
            } else {
                let units: Vec<u16> = first.into_iter().chain([unit]).collect();
                let text = String::from_utf16_lossy(&units);
                if !text.starts_with(char::is_control) {
                    with(|host| {
                        host.input.ctrl = false;
                        host.input.text.push_str(&text);
                        host.frame();
                    });
                }
            }
        }
        WM_IME_STARTCOMPOSITION => {
            with(|host| {
                let scale = scale(window);
                if let Some(caret) = host.memory.caret {
                    let context = ImmGetContext(window);
                    let at = POINT { x: (caret.0 * scale) as i32, y: (caret.1 * scale) as i32 };
                    let _ = ImmSetCompositionWindow(context, &COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: at, ..Default::default() });
                    let _ = ImmReleaseContext(window, context);
                }
            });
            return DefWindowProcW(window, message, w, l);
        }
        WM_SETCURSOR if l.0 as u32 & 0xFFFF == HTCLIENT => return LRESULT(1),
        WM_DROPFILES => {
            let drop = HDROP(w.0 as *mut _);
            let files = (0..DragQueryFileW(drop, u32::MAX, None)).map(|index| {
                let mut name = vec![0; DragQueryFileW(drop, index, None) as usize + 1];
                let length = DragQueryFileW(drop, index, Some(&mut name)) as usize;
                PathBuf::from(String::from_utf16_lossy(&name[..length]))
            });
            let files = files.collect();
            DragFinish(drop);
            with(|host| {
                host.content.files(files);
                host.again = true;
            });
        }
        WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED => {
            with(|host| {
                host.content.colours_changed();
                host.again = true;
            });
        }
        WM_CLOSE => PostQuitMessage(0),
        _ if message == TICK || (OWN..0xC000).contains(&message) => _ = with(|host| host.again |= host.content.message(message, w, l)),
        _ => return DefWindowProcW(window, message, w, l),
    }
    done
}

fn button(w: WPARAM) -> Option<u32> {
    Some(w.0 as u32).filter(|part| [HTCLOSE, HTMAXBUTTON, HTMINBUTTON].contains(part))
}

fn track(window: HWND, how: TRACKMOUSEEVENT_FLAGS) {
    let mut about = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: how, hwndTrack: window, dwHoverTime: 0 };
    let _ = unsafe { TrackMouseEvent(&mut about) };
}

/// Brings a window that is open already to the front and gives it a message. False if there is none.
pub fn show(class: PCWSTR, message: u32, what: usize) -> bool {
    let Ok(window) = (unsafe { FindWindowW(class, None) }) else {
        return false;
    };
    unsafe {
        let _ = PostMessageW(Some(window), message, WPARAM(what), LPARAM(0));
        if IsIconic(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        }
        SetForegroundWindow(window).as_bool()
    }
}

/// Closes it as if the user had done so.
pub fn close(window: HWND) {
    let _ = unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
}

/// Opens the window and stays until it is closed. `make` gets the window for messages from threads.
/// `quiet` opens it behind all others and without taking the keyboard, for tests.
pub fn run(class: PCWSTR, title: &str, shape: Shape, quiet: bool, make: impl FnOnce(HWND) -> Box<dyn Content>) -> Result<()> {
    unsafe {
        let module: HINSTANCE = GetModuleHandleW(None)?.into();
        // Icon number 1 of the program.
        #[allow(clippy::manual_dangling_ptr)]
        let icon = LoadIconW(Some(module), PCWSTR(1 as *const u16)).unwrap_or_default();
        let kind = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(answer), hInstance: module, lpszClassName: class, hIcon: icon, ..Default::default() };
        RegisterClassW(&kind);
        let title = HSTRING::from(title);
        let place = CW_USEDEFAULT;
        let style = if shape.least.is_some() { WS_OVERLAPPEDWINDOW } else { WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX };
        let window =
            CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP, class, &title, style, place, place, 100, 100, None, None, Some(module), None)?;
        let content = make(window);
        let colours = content.colours();
        dark(window, !colours.light);
        DragAcceptFiles(window, true);
        HOST.set(Some(Host {
            window,
            shape,
            paint: None,
            born: 0,
            memory: Memory::default(),
            input: Input::default(),
            content,
            colours,
            again: true,
            caption: (None, None),
            active: true,
        }));
        // In the middle of the screen, and never larger than it.
        let scale = scale(window);
        let mut about = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut about);
        let work = about.rcWork;
        let (wide, high) = (((shape.size.0 * scale) as i32).min(work.right - work.left), ((shape.size.1 * scale) as i32).min(work.bottom - work.top));
        let (x, y) = ((work.left + work.right - wide) / 2, (work.top + work.bottom - high) / 2);
        let (after, how) = if quiet { (HWND_BOTTOM, SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW) } else { (HWND_TOP, SWP_FRAMECHANGED | SWP_SHOWWINDOW) };
        SetWindowPos(window, Some(after), x, y, wide, high, how)?;

        let mut message = MSG::default();
        'open: loop {
            let moving = HOST.with(|host| host.try_borrow().is_ok_and(|host| host.as_ref().is_some_and(|host| host.again)));
            if !moving && !GetMessageW(&mut message, None, 0, 0).as_bool() {
                break;
            }
            if !moving {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT {
                    break 'open;
                }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            with(|host| {
                if host.again {
                    host.frame();
                }
            });
        }
        drop(HOST.take());
        let _ = DestroyWindow(window);
        Ok(())
    }
}
