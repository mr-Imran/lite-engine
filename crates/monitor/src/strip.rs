//! The window inside of the taskbar with the numbers, and the thread that asks for them.
//!
//! It is a child of the taskbar, so it moves, hides and goes with it. That also means that Explorer
//! has to wait for this thread when somebody clicks there, so nothing here may take long.

use crate::feed::{Feed, Known};
use crate::letter::Letter;
use crate::panel;
use crate::readout::{self, Look, Sheet};
use lite_bar::seat::{self, Seat};
use lite_bar::Surface;
use lite_core::settings::Readout;
use lite_draw::Canvas;
use lite_style::motion::{Timeline, Tween, HOVER, PRESS};
use lite_style::system::System;
use lite_style::tokens::Palette;
use std::cell::RefCell;
use std::sync::{mpsc, Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::{w, Interface, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The window that is seen, and one that never is: only windows of their own hear from Windows that
/// the user has changed its colours.
const CLASS: PCWSTR = w!("LiteEngineReadout");
const KEEPER: PCWSTR = w!("LiteEngineMonitor");

const CHANGED: u32 = WM_APP + 1;
const TOGGLE: u32 = WM_APP + 2;
const END: u32 = WM_APP + 3;
/// The panel says that it is there, and that it is gone.
pub(crate) const HELLO: u32 = WM_APP + 4;
pub(crate) const CLOSED: u32 = WM_APP + 5;

const TICK: usize = 1;
const FRAME: usize = 2;
const SECOND: u32 = 1000;

/// The word that starts the program as a panel. After it comes the number of the window that asks.
pub const LOAD: &str = "--load";
/// So long a panel may take until it says that it is there.
const PATIENCE: Duration = Duration::from_secs(3);

/// Starts this program with these words, on its own.
pub type Start = fn(&[&str]);

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub readout: Readout,
    /// The screens are off, or somebody else sits at the computer.
    pub unseen: bool,
}

type Shared = Mutex<Option<Plan>>;

pub(crate) fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Without a plan there is no thread.
pub struct Monitor {
    shared: Arc<Shared>,
    start: Start,
    running: Option<(isize, JoinHandle<()>)>,
}

impl Monitor {
    pub fn new(start: Start) -> Self {
        Self { shared: Arc::default(), start, running: None }
    }

    pub fn set(&mut self, plan: Option<Plan>) {
        if plan.is_none() {
            self.end();
            return;
        }
        if std::mem::replace(&mut *lock(&self.shared), plan.clone()) == plan && self.running.is_some() {
            return;
        }
        if self.running.is_none() {
            let (say, hear) = mpsc::channel();
            let (shared, start) = (self.shared.clone(), self.start);
            let thread = std::thread::Builder::new().name("readout".into()).spawn(move || run(shared, start, &say));
            self.running = thread.ok().and_then(|thread| Some((hear.recv().ok()?, thread)));
        } else {
            self.say(CHANGED);
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// Opens the panel, or closes it.
    pub fn toggle(&self) {
        self.say(TOGGLE);
    }

    fn say(&self, what: u32) {
        if let Some((window, _)) = &self.running {
            let _ = unsafe { PostMessageW(Some(HWND(*window as *mut _)), what, WPARAM(0), LPARAM(0)) };
        }
    }

    fn end(&mut self) {
        self.say(END);
        if let Some((_, thread)) = self.running.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.end();
    }
}

/// The picture of the numbers. It is painted by the processor: it is small, and the graphics chip can
/// go on sleeping.
struct Picture {
    surface: Surface,
    size: (i32, i32),
    /// Only there while the pointer is, or when there is something that was never painted before.
    painter: Option<(ID2D1DCRenderTarget, Canvas)>,
    sheet: Option<Sheet>,
}

impl Picture {
    fn new(size: (i32, i32)) -> Option<Self> {
        Some(Self { surface: Surface::new(size.0, size.1)?, size, painter: None, sheet: None })
    }

    fn painter(&mut self, scale: f32) -> Result<(ID2D1DCRenderTarget, Canvas)> {
        if let Some(painter) = self.painter.take() {
            return Ok(painter);
        }
        let about = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0 * scale,
            dpiY: 96.0 * scale,
            ..Default::default()
        };
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target = factory.CreateDCRenderTarget(&about)?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            target.BindDC(self.surface.dc, &RECT { left: 0, top: 0, right: self.size.0, bottom: self.size.1 })?;
            Ok((target.clone(), Canvas::new(&target.cast()?)?))
        }
    }

    fn paint((target, canvas): &(ID2D1DCRenderTarget, Canvas), draw: impl FnOnce(&Canvas)) -> Result<()> {
        unsafe {
            target.BeginDraw();
            // Not quite nothing, since clicks go through where there is nothing.
            target.Clear(Some(&D2D1_COLOR_F { a: 0.004, ..Default::default() }));
            draw(canvas);
            target.EndDraw(None, None)
        }
    }

    /// The pointer is on it, so it is painted as it is in this moment.
    fn paint_live(&mut self, scale: f32, draw: impl FnOnce(&Canvas)) -> Result<()> {
        let painter = self.painter(scale)?;
        Self::paint(&painter, draw)?;
        self.painter = Some(painter);
        Ok(())
    }

    /// Only digits have changed, if anything.
    fn paint_digits(&mut self, look: Look, known: &Known) -> Result<()> {
        if self.sheet.as_ref().is_none_or(|sheet| sheet.look != look) {
            let painter = self.painter(look.scale)?;
            self.sheet = Sheet::new(look, &painter.1, |draw| {
                Self::paint(&painter, draw).ok()?;
                Some(self.surface.pixels().to_vec())
            });
        }
        self.painter = None;
        self.sheet.as_ref().ok_or(E_FAIL)?.show(known, self.surface.pixels());
        Ok(())
    }

    fn show(&self, window: HWND) -> Result<()> {
        unsafe {
            let size = SIZE { cx: self.size.0, cy: self.size.1 };
            let mix = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
            UpdateLayeredWindow(window, None, None, Some(&size), Some(self.surface.dc), Some(&POINT::default()), COLORREF(0), Some(&mix), ULW_ALPHA)
        }
    }
}

struct Strip {
    shared: Arc<Shared>,
    keeper: HWND,
    plan: Plan,
    feed: Feed,
    /// The window in the taskbar and where it is, once there is a taskbar.
    window: Option<(HWND, Seat)>,
    picture: Option<Picture>,
    palette: Palette,
    line: Timeline,
    clock: Instant,
    hover: Tween,
    press: Tween,
    /// What was painted last.
    drawn: Option<[u64; 4]>,
    start: Start,
    panel: Option<HWND>,
    /// When a panel was started that has not said anything yet.
    asked: Option<Instant>,
    /// The panel was open when the button went down. The click has closed it already then.
    was_open: bool,
    closed: Instant,
}

thread_local! {
    static STRIP: RefCell<Option<Strip>> = const { RefCell::new(None) };
}

fn with(work: impl FnOnce(&mut Strip)) {
    STRIP.with(|strip| {
        if let Ok(mut strip) = strip.try_borrow_mut() {
            strip.as_mut().map(work);
        }
    });
}

/// Whether the program in front fills the screen, as games and films do.
fn is_full(screen: &RECT) -> bool {
    let mut area = RECT::default();
    unsafe {
        let front = GetForegroundWindow();
        if front.is_invalid() || GetWindowRect(front, &mut area).is_err() || WINDOW_STYLE(GetWindowLongPtrW(front, GWL_STYLE) as u32).contains(WS_CAPTION) {
            return false;
        }
        let mut name = [0; 16];
        let length = GetClassNameW(front, &mut name) as usize;
        let shell = [w!("Progman"), w!("WorkerW")].iter().any(|shell| shell.as_wide() == &name[..length]);
        !shell && area.left <= screen.left && area.top <= screen.top && area.right >= screen.right && area.bottom >= screen.bottom
    }
}

impl Strip {
    fn new(shared: Arc<Shared>, start: Start, keeper: HWND) -> Option<Self> {
        let plan = lock(&shared).clone()?;
        let mut strip = Self {
            shared,
            keeper,
            plan,
            feed: Feed::default(),
            window: None,
            picture: None,
            palette: Palette::new(false, [0; 3], true),
            line: Timeline::default(),
            clock: Instant::now(),
            hover: Tween::at(0.0),
            press: Tween::at(0.0),
            drawn: None,
            start,
            panel: None,
            asked: None,
            was_open: false,
            closed: Instant::now(),
        };
        strip.look_at_windows();
        Some(strip)
    }

    /// The colours and habits that the user has chosen in Windows.
    fn look_at_windows(&mut self) {
        let system = System::now();
        self.palette = Palette::new(system.light_taskbar, system.accent, true);
        self.line.moves = system.moves;
        self.drawn = None;
        let every = match () {
            () if self.plan.unseen => 0,
            () if system.saves_battery => 2 * SECOND,
            () => SECOND,
        };
        self.after(TICK, every);
    }

    /// 0 stops the timer. Windows may let it ring a little later, together with others.
    fn after(&self, timer: usize, milli: u32) {
        unsafe {
            if milli == 0 {
                let _ = KillTimer(Some(self.keeper), timer);
            } else {
                SetCoalescableTimer(Some(self.keeper), timer, milli, None, if timer == TICK { 32 } else { TIMERV_NO_COALESCING });
            }
        }
    }

    fn change(&mut self) {
        let plan = lock(&self.shared).clone();
        if let Some(plan) = plan {
            self.plan = plan;
            self.look_at_windows();
            self.settle();
            self.paint();
        }
    }

    fn tick(&mut self) {
        self.feed.look();
        self.write();
        self.settle();
        self.paint();
    }

    /// Tells the panel everything there is to know.
    fn write(&mut self) {
        // It may have ended without a word.
        self.panel = self.panel.filter(|panel| unsafe { IsWindow(Some(*panel)) }.as_bool());
        let (Some(panel), Some((_, seat))) = (self.panel, self.window) else {
            return;
        };
        let letter = Letter { known: self.feed.known, seat, fahrenheit: self.plan.readout.fahrenheit }.write();
        let about = COPYDATASTRUCT { dwData: 0, cbData: size_of_val(letter.as_slice()) as u32, lpData: letter.as_ptr().cast_mut().cast() };
        // The taskbar waits for us, so we do not wait for a panel that hangs.
        unsafe { SendMessageTimeoutW(panel, WM_COPYDATA, WPARAM(self.keeper.0 as usize), LPARAM((&raw const about) as isize), SMTO_ABORTIFHUNG, 100, None) };
    }

    fn say_to_panel(&self, what: u32) -> bool {
        self.panel.is_some_and(|panel| unsafe { PostMessageW(Some(panel), what, WPARAM(0), LPARAM(0)) }.is_ok())
    }

    /// Keeps the window where there is room for it. The taskbar may have changed, or be another one.
    fn settle(&mut self) {
        let upright = self.window.as_ref().is_some_and(|(_, seat)| seat.edge.upright());
        let mut found = seat::take(readout::long(&self.plan.readout, upright));
        if let Some(seat) = found.filter(|seat| seat.edge.upright() != upright) {
            found = seat::take(readout::long(&self.plan.readout, seat.edge.upright()));
        }
        let Some(seat) = found else {
            self.leave();
            return;
        };
        let known = self.window.filter(|(window, before)| before.bar == seat.bar && unsafe { IsWindow(Some(*window)) }.as_bool());
        if known.is_some_and(|(_, before)| before == seat) {
            return;
        }
        let bar = HWND(seat.bar as *mut _);
        let window = known.map(|known| known.0).or_else(|| {
            self.leave();
            let module = unsafe { GetModuleHandleW(None) }.ok()?;
            let how = WS_EX_LAYERED | WS_EX_NOACTIVATE;
            unsafe { CreateWindowExW(how, CLASS, w!("CPU, memory, graphics and temperature"), WS_CHILD, 0, 0, 0, 0, Some(bar), None, Some(module.into()), None) }.ok()
        });
        let Some(window) = window else {
            return;
        };
        let size = (seat.area.right - seat.area.left, seat.area.bottom - seat.area.top);
        let mut corner = POINT { x: seat.area.left, y: seat.area.top };
        unsafe {
            let _ = ScreenToClient(bar, &mut corner);
            let _ = SetWindowPos(window, Some(HWND_TOP), corner.x, corner.y, size.0, size.1, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
        if self.picture.as_ref().is_none_or(|picture| picture.size != size) || known.is_none_or(|(_, before)| before.scale != seat.scale) {
            self.picture = Picture::new(size);
        }
        self.window = Some((window, seat));
        self.drawn = None;
    }

    fn leave(&mut self) {
        if let Some((window, _)) = self.window.take() {
            let _ = unsafe { DestroyWindow(window) };
        }
        self.picture = None;
    }

    /// Paints if there is anything new to be seen.
    fn paint(&mut self) {
        self.line.frame(self.clock.elapsed().as_secs_f64());
        self.clock = Instant::now();
        let (hover, press) = (self.hover.get(&mut self.line), self.press.get(&mut self.line));
        let (Some((window, seat)), Some(picture)) = (&self.window, &mut self.picture) else {
            return;
        };
        if self.plan.unseen || is_full(&seat.screen) {
            self.drawn = None;
            return;
        }
        let moves = self.line.running() > 0;
        let state = readout::state(&self.feed.known, &self.plan.readout);
        if self.drawn != Some(state) || moves {
            let size = (picture.size.0 as f32 / seat.scale, picture.size.1 as f32 / seat.scale);
            let (known, wanted, palette, upright) = (&self.feed.known, &self.plan.readout, &self.palette, seat.edge.upright());
            let painted = if moves || hover > 0.0 {
                let words = |metric| readout::said(known, metric, wanted.fahrenheit);
                picture.paint_live(seat.scale, |on| readout::draw(on, size, upright, &known.levels, wanted, palette, &words, hover, press))
            } else {
                let look = Look { size: picture.size, scale: seat.scale, upright, wanted: wanted.clone(), palette: *palette, levels: known.levels };
                picture.paint_digits(look, known)
            };
            let shown = painted.and_then(|()| picture.show(*window));
            // Once more after the last frame of a movement, when it has arrived.
            self.drawn = (shown.is_ok() && !moves).then_some(state);
            if shown.is_err() {
                self.picture = None;
            }
        }
        self.after(FRAME, if moves { 10 } else { 0 });
    }

    fn point(&mut self, on: bool, down: bool) {
        self.line.frame(self.clock.elapsed().as_secs_f64());
        self.clock = Instant::now();
        self.hover.go(f32::from(u8::from(on)), HOVER, &self.line);
        self.press.go(f32::from(u8::from(down)), PRESS, &self.line);
        self.drawn = None;
        self.paint();
    }

    fn toggle(&mut self) {
        if self.say_to_panel(panel::TOGGLE) || self.asked.is_some_and(|asked| asked.elapsed() < PATIENCE) {
            return;
        }
        if self.feed.known.number == 0 {
            self.tick();
        }
        self.asked = Some(Instant::now());
        // The user has just clicked on us, and not on the panel. So it needs our word to come to the front.
        let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
        (self.start)(&[LOAD, &(self.keeper.0 as isize).to_string()]);
    }
}

unsafe extern "system" fn answer(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => with(|strip| {
            if strip.hover.aim() == 0.0 {
                let mut about = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut about);
                strip.point(true, false);
            }
        }),
        WM_MOUSELEAVE => with(|strip| strip.point(false, false)),
        WM_LBUTTONDOWN => with(|strip| {
            // A click beside the panel closes it, also a click on this.
            strip.was_open = strip.panel.is_some() || strip.closed.elapsed() < Duration::from_millis(250);
            strip.point(true, true);
        }),
        WM_LBUTTONUP => with(|strip| {
            strip.point(true, false);
            if !std::mem::take(&mut strip.was_open) {
                strip.toggle();
            }
        }),
        _ => return DefWindowProcW(window, message, w, l),
    }
    LRESULT(0)
}

unsafe extern "system" fn keep(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_TIMER if w.0 == TICK => with(Strip::tick),
        WM_TIMER => with(Strip::paint),
        CHANGED => with(Strip::change),
        TOGGLE => with(Strip::toggle),
        HELLO => with(|strip| {
            (strip.panel, strip.asked) = (Some(HWND(l.0 as *mut _)), None);
            strip.write();
        }),
        CLOSED => with(|strip| (strip.panel, strip.closed) = (None, Instant::now())),
        WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED | WM_POWERBROADCAST | WM_DISPLAYCHANGE => {
            with(|strip| {
                strip.look_at_windows();
                strip.settle();
                strip.paint();
            });
            return DefWindowProcW(window, message, w, l);
        }
        END => PostQuitMessage(0),
        _ => return DefWindowProcW(window, message, w, l),
    }
    LRESULT(0)
}

fn run(shared: Arc<Shared>, start: Start, say: &mpsc::Sender<isize>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let module: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        for (class, procedure) in [(CLASS, answer as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT), (KEEPER, keep)] {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: module, lpszClassName: class, hCursor: cursor, ..Default::default() });
        }
        let Ok(keeper) = CreateWindowExW(WS_EX_TOOLWINDOW, KEEPER, None, WS_POPUP, 0, 0, 0, 0, None, None, Some(module), None) else {
            return;
        };
        STRIP.set(Strip::new(shared, start, keeper));
        let _ = say.send(keeper.0 as isize);
        with(|strip| {
            strip.settle();
            strip.paint();
        });
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
        if let Some(mut strip) = STRIP.take() {
            strip.say_to_panel(panel::CLOSE);
            strip.leave();
            seat::give_back();
        }
        let _ = DestroyWindow(keeper);
    }
}
