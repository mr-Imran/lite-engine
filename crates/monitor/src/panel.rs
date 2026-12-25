//! The window of the panel. It has a thread and a graphics device of its own, which both end when it
//! is closed.

use crate::feed::Known;
use crate::page::{Act, Page, Tab, HIGH, WIDE};
use crate::strip::{lock, tell_closed, Ask, Shared};
use lite_access::{Access, Wish};
use lite_bar::seat::Seat;
use lite_bar::{is_windows_11, Edge};
use lite_draw::{Canvas, Point};
use lite_sources::machine::{Facts, Survey};
use lite_style::motion::{Presence, Timeline, RISE_PANEL};
use lite_style::system::System;
use lite_style::tokens::{radius, space, Colour, Palette};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, Interface, Owned, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::INFINITE;
use windows::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("LiteEnginePanel");
/// Something was measured.
pub(crate) const NEWS: u32 = WM_APP + 1;
pub(crate) const CLOSE: u32 = WM_APP + 2;
/// The facts are there, or have changed.
const TOLD: u32 = WM_APP + 3;

/// Somebody uses a control from outside, such as a screen reader.
const WISH: u32 = WM_APP + 4;

/// Room around the panel for its shadow, where Windows does not draw one.
const AIR: f32 = 28.0;
/// Between the panel and the taskbar.
const GAP: f32 = space::M;
/// How often the facts are looked up.
const SURVEY: Duration = Duration::from_secs(2);

/// Tests open it behind everything else, where it must not take the keyboard.
fn is_quiet() -> bool {
    std::env::var_os("LITE_ENGINE_TASKBAR").is_some()
}

struct Tools {
    layers: IDCompositionDevice,
    to: ID2D1DeviceContext,
    canvas: Canvas,
    chain: IDXGISwapChain2,
    onto: ID2D1Bitmap1,
    /// Says when the next frame can be begun.
    ready: Owned<HANDLE>,
    visual: IDCompositionVisual,
    effect: IDCompositionEffectGroup,
    _target: IDCompositionTarget,
    /// The shadow and the ground, which stay the same.
    ground: Option<(Palette, ID2D1Bitmap1)>,
    size: (u32, u32),
}

impl Tools {
    fn new(window: HWND, size: (u32, u32), scale: f32) -> Result<Self> {
        let how = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS;
        let make = |kind| {
            let mut device = None;
            unsafe { D3D11CreateDevice(None, kind, HMODULE::default(), how, None, D3D11_SDK_VERSION, Some(&mut device), None, None) }?;
            device.ok_or(E_FAIL.into())
        };
        let device: ID3D11Device = make(D3D_DRIVER_TYPE_HARDWARE).or_else(|_: windows::core::Error| make(D3D_DRIVER_TYPE_WARP))?;
        let dxgi: IDXGIDevice1 = device.cast()?;
        unsafe {
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let to = factory.CreateDevice(&dxgi)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            to.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            to.SetDpi(96.0 * scale, 96.0 * scale);
            let about = DXGI_SWAP_CHAIN_DESC1 {
                Width: size.0,
                Height: size.1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32,
                ..Default::default()
            };
            let maker: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let chain: IDXGISwapChain2 = maker.CreateSwapChainForComposition(&device, &about, None)?.cast()?;
            chain.SetMaximumFrameLatency(1)?;
            let ready = Owned::new(chain.GetFrameLatencyWaitableObject());
            let surface: IDXGISurface = chain.GetBuffer(0)?;
            let onto = to.CreateBitmapFromDxgiSurface(&surface, Some(&kind(scale, D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW)))?;
            let layers: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let target = layers.CreateTargetForHwnd(window, true)?;
            let visual = layers.CreateVisual()?;
            let effect = layers.CreateEffectGroup()?;
            effect.SetOpacity2(0.0)?;
            visual.SetEffect(&effect)?;
            visual.SetContent(&chain)?;
            target.SetRoot(&visual)?;
            layers.Commit()?;
            let canvas = Canvas::new(&to.cast()?)?;
            Ok(Self { layers, to, canvas, chain, onto, ready, visual, effect, _target: target, ground: None, size })
        }
    }
}

fn kind(scale: f32, options: D2D1_BITMAP_OPTIONS) -> D2D1_BITMAP_PROPERTIES1 {
    D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0 * scale,
        dpiY: 96.0 * scale,
        bitmapOptions: options,
        ..Default::default()
    }
}

struct Panel {
    window: HWND,
    tools: Option<Tools>,
    page: Page,
    known: Known,
    facts: Arc<Mutex<Option<Facts>>>,
    /// The temperatures of the drives are wanted.
    warmth: Arc<AtomicBool>,
    shared: Arc<Shared>,
    access: Access,
    presence: Presence,
    clock: Instant,
    scale: f32,
    edge: Edge,
    /// Where the panel begins in its window.
    corner: Point,
    /// Windows draws the ground, the round corners and the shadow.
    system: bool,
    mouse: Option<Point>,
    down: bool,
    /// Something is to be painted that does not move.
    dirty: bool,
    done: bool,
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

fn with(work: impl FnOnce(&mut Panel)) {
    PANEL.with(|panel| {
        if let Ok(mut panel) = panel.try_borrow_mut() {
            panel.as_mut().map(work);
        }
    });
}

fn look(system: &System, backdrop: bool) -> Palette {
    Palette::new(system.light, system.accent, backdrop && system.clear)
}

impl Panel {
    /// Goes on with the time, so that a movement that begins now begins now.
    fn pass(&mut self) {
        self.page.line.frame(self.clock.elapsed().as_secs_f64());
        self.clock = Instant::now();
    }

    fn close(&mut self) {
        self.pass();
        self.presence.exit(&self.page.line);
        self.dirty = true;
    }

    fn system_changed(&mut self) {
        self.pass();
        let system = System::now();
        self.page.line.moves = system.moves;
        self.page.set_look(look(&system, self.system));
        dark(self.window, !system.light);
        self.dirty = true;
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::Go(tab) => {
                self.page.go(tab);
                self.warmth.store(tab == Tab::Heat, Ordering::Release);
            }
            Act::Settings => {
                (self.shared.ask)(Ask::Settings);
                self.close();
            }
        }
    }

    fn point(&mut self, l: LPARAM) -> Point {
        let at = |bits: isize| (bits & 0xFFFF) as i16 as f32 / self.scale;
        (at(l.0) - self.corner.0, at(l.0 >> 16) - self.corner.1)
    }

    fn mouse(&mut self, at: Option<Point>, down: bool) {
        self.pass();
        (self.mouse, self.down) = (at, down);
        self.page.point(at, down);
        self.dirty = true;
    }

    fn key(&mut self, key: VIRTUAL_KEY) {
        self.pass();
        let held = |key: VIRTUAL_KEY| unsafe { GetKeyState(i32::from(key.0)) } < 0;
        let on_tabs = self.page.focused().is_none_or(|control| control.is_tab);
        match key {
            VK_ESCAPE => self.close(),
            VK_TAB if held(VK_CONTROL) => self.page.neighbour(held(VK_SHIFT)),
            VK_TAB => self.page.step(held(VK_SHIFT)),
            VK_LEFT | VK_RIGHT if on_tabs => self.page.neighbour(key == VK_LEFT),
            VK_RETURN | VK_SPACE => {
                if let Some(act) = self.page.focused().map(|control| control.act) {
                    self.act(act);
                }
            }
            VK_F11 => self.page.line.slow ^= true,
            VK_F12 => self.page.watch.shown ^= true,
            _ => return,
        }
        self.warmth.store(self.page.tab == Tab::Heat, Ordering::Release);
        self.dirty = true;
    }

    /// The shadow and the ground of the panel, as one picture.
    fn ground(&self, tools: &mut Tools) -> Result<()> {
        let palette = *self.page.palette();
        if self.system || tools.ground.as_ref().is_some_and(|ground| ground.0 == palette) {
            return Ok(());
        }
        unsafe {
            let size = D2D_SIZE_U { width: tools.size.0, height: tools.size.1 };
            let picture = tools.to.CreateBitmap(size, None, 0, &kind(self.scale, D2D1_BITMAP_OPTIONS_TARGET))?;
            tools.to.SetTarget(&picture);
            tools.to.BeginDraw();
            tools.to.Clear(Some(&D2D1_COLOR_F::default()));
            let (x, y) = self.corner;
            let strong = if palette.light { 0.014 } else { 0.03 };
            for step in 0..14 {
                let by = 1.0 + step as f32 * 1.7;
                let spot = (x - by, y - by + 4.0, WIDE + 2.0 * by, HIGH + 2.0 * by);
                tools.canvas.fill(spot, radius::PANEL + by, Colour::hex(0).at(strong));
            }
            let all = (x, y, WIDE, HIGH);
            tools.canvas.fill(all, radius::PANEL, palette.panel);
            tools.canvas.edge(all, radius::PANEL, palette.edge);
            tools.to.EndDraw(None, None)?;
            tools.ground = Some((palette, picture));
        }
        Ok(())
    }

    fn paint(&mut self, tools: &mut Tools) -> Result<()> {
        self.pass();
        let begun = Instant::now();
        self.dirty = false;
        self.ground(tools)?;
        let facts = lock(&self.facts);
        unsafe {
            tools.to.SetTarget(&tools.onto);
            tools.to.BeginDraw();
            tools.to.Clear(Some(&D2D1_COLOR_F::default()));
            if let Some((_, ground)) = &tools.ground {
                tools.to.DrawBitmap(ground, None, 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None);
            }
            let on = &tools.canvas;
            if self.system {
                on.fill((0.0, 0.0, WIDE, HIGH), 0.0, self.page.palette().panel);
            }
            let (page, known) = (&mut self.page, &self.known);
            on.moved(1.0, 1.0, (0.0, 0.0), self.corner, || page.frame(on, known, facts.as_ref()));
            tools.to.EndDraw(None, None)?;
            tools.to.SetTarget(None);
            tools.chain.Present(1, DXGI_PRESENT(0)).ok()?;
            let line = &mut self.page.line;
            let seen = self.presence.get(line);
            let far = self.presence.below(RISE_PANEL, line) * self.scale;
            // Away from the taskbar, wherever that is.
            let (x, y) = match self.edge {
                Edge::Bottom => (0.0, far),
                Edge::Top => (0.0, -far),
                Edge::Left => (-far, 0.0),
                Edge::Right => (far, 0.0),
            };
            tools.effect.SetOpacity2(seen)?;
            tools.visual.SetOffsetX2(x)?;
            tools.visual.SetOffsetY2(y)?;
            tools.layers.Commit()?;
        }
        self.done = self.presence.is_gone(&self.page.line);
        let now = self.page.line.now();
        self.page.watch.frame(now, begun.elapsed().as_secs_f32());
        // Not while things move, since nobody can read that fast.
        if self.access.is_asked() && self.page.line.running() == 0 {
            self.access.set(self.page.nodes(&self.known, self.scale, self.corner));
        }
        Ok(())
    }

    /// Paints, and says for how long that is enough: `None` until something happens.
    fn frame(&mut self) -> Option<Duration> {
        if self.tools.is_none() {
            let mut area = RECT::default();
            let _ = unsafe { GetClientRect(self.window, &mut area) };
            self.tools = Tools::new(self.window, (area.right as u32, area.bottom as u32), self.scale).ok();
        }
        let Some(mut tools) = self.tools.take() else {
            // Not even the processor can paint: then there is no panel.
            self.done = true;
            return None;
        };
        if self.paint(&mut tools).is_err() {
            // The graphics chip was changed, or its driver was started again.
            self.dirty = true;
            return Some(Duration::from_millis(100));
        }
        self.tools = Some(tools);
        if self.page.line.running() > 0 { Some(Duration::ZERO) } else { self.page.glides(self.scale) }
    }
}

fn dark(window: HWND, on: bool) {
    let on = windows::core::BOOL::from(on);
    let _ = unsafe { DwmSetWindowAttribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const on).cast(), 4) };
}

/// Windows 11 has a ground for such panels: what is behind it, very soft. The answer is whether it does.
fn backdrop(window: HWND) -> bool {
    if !is_windows_11() {
        return false;
    }
    let (kind, round) = (DWMSBT_TRANSIENTWINDOW, DWMWCP_ROUND);
    unsafe {
        let _ = DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const round).cast(), 4);
        let all = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        let _ = DwmExtendFrameIntoClientArea(window, &all);
        DwmSetWindowAttribute(window, DWMWA_SYSTEMBACKDROP_TYPE, (&raw const kind).cast(), 4).is_ok()
    }
}

unsafe extern "system" fn answer(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        NEWS => with(|panel| {
            panel.pass();
            panel.known = *lock(&panel.shared.known);
            panel.page.news(&panel.known);
            panel.dirty = true;
        }),
        TOLD => with(|panel| {
            panel.pass();
            panel.page.tell();
            panel.dirty = true;
        }),
        CLOSE | WM_CLOSE => with(Panel::close),
        WM_ACTIVATE if w.0 & 0xFFFF == WA_INACTIVE as usize && !is_quiet() => with(Panel::close),
        WM_MOUSEMOVE => with(|panel| {
            if panel.mouse.is_none() {
                let mut about = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut about);
            }
            let at = panel.point(l);
            // Windows says it again and again while the pointer rests.
            if panel.mouse != Some(at) {
                panel.mouse(Some(at), panel.down);
            }
        }),
        WM_MOUSELEAVE => with(|panel| panel.mouse(None, false)),
        WM_LBUTTONDOWN => with(|panel| {
            let at = panel.point(l);
            if at.0 < 0.0 || at.1 < 0.0 || at.0 > WIDE || at.1 > HIGH {
                return panel.close();
            }
            panel.page.by_key = false;
            panel.mouse(Some(at), true);
        }),
        WM_LBUTTONUP => with(|panel| {
            let at = panel.point(l);
            let chosen = panel.page.at(at).copied().filter(|_| panel.down);
            panel.mouse(Some(at), false);
            if let Some(control) = chosen {
                panel.act(control.act);
            }
        }),
        WM_KEYDOWN | WM_SYSKEYDOWN if (message == WM_KEYDOWN || w.0 as u16 == VK_F10.0) => with(|panel| panel.key(VIRTUAL_KEY(w.0 as u16))),
        WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED => with(Panel::system_changed),
        WISH => with(|panel| {
            panel.pass();
            match (Wish::read(l), panel.page.by_id(w.0 as u32 as i32).map(|control| control.act)) {
                (Wish::Press, Some(act)) => panel.act(act),
                (Wish::Focus, Some(_)) => panel.page.focus_on(w.0 as u32 as i32),
                _ => {}
            }
            panel.dirty = true;
        }),
        WM_GETOBJECT => {
            let mut done = None;
            with(|panel| {
                done = panel.access.answer(w, l);
                panel.dirty = true;
            });
            return done.unwrap_or_else(|| DefWindowProcW(window, message, w, l));
        }
        WM_ERASEBKGND => return LRESULT(1),
        _ => return DefWindowProcW(window, message, w, l),
    }
    LRESULT(0)
}

/// Asks for the facts on a thread of its own, since some of them take a while.
fn survey(window: isize, facts: Arc<Mutex<Option<Facts>>>, warmth: Arc<AtomicBool>) -> Option<std::thread::JoinHandle<()>> {
    let work = move || {
        let mut survey = Survey::new();
        let mut round = 0u32;
        loop {
            *lock(&facts) = Some(survey.facts.clone());
            if unsafe { PostMessageW(Some(HWND(window as *mut _)), TOLD, WPARAM(0), LPARAM(0)) }.is_err() {
                return;
            }
            // Whoever closes the panel wakes us.
            let wanted = warmth.load(Ordering::Acquire);
            std::thread::park_timeout(SURVEY);
            if Arc::strong_count(&facts) == 1 {
                return;
            }
            round = if warmth.load(Ordering::Acquire) { round + 1 } else { 0 };
            survey.look(round % 3 == 1 || warmth.load(Ordering::Acquire) != wanted);
        }
    };
    std::thread::Builder::new().name("facts".into()).spawn(work).ok()
}

/// Opens the panel beside the numbers. Does nothing if there is one.
pub(crate) fn open(shared: Arc<Shared>, seat: Seat, fahrenheit: bool) {
    if shared.panel.compare_exchange(0, -1, Ordering::AcqRel, Ordering::Acquire).is_err() {
        return;
    }
    let its = shared.clone();
    let thread = std::thread::Builder::new().name("panel".into()).spawn(move || {
        let _ = run(&its, &seat, fahrenheit);
        its.panel.store(0, Ordering::Release);
        tell_closed();
    });
    if thread.is_err() {
        shared.panel.store(0, Ordering::Release);
    }
}

/// Where the window goes, and where the panel begins in it.
fn place(seat: &Seat, system: bool) -> (RECT, Point) {
    let unit = |length: f32| (length * seat.scale).round() as i32;
    let (from, to) = seat.edge.along(&seat.area);
    let far = seat.edge.depth(&seat.area) + unit(GAP);
    let (x, y) = seat.edge.beside(&seat.screen, (from + to) / 2, far, (unit(WIDE), unit(HIGH)), unit(GAP));
    let panel = RECT { left: x, top: y, right: x + unit(WIDE), bottom: y + unit(HIGH) };
    if system {
        return (panel, (0.0, 0.0));
    }
    // Room for the shadow, but not over the taskbar: the panel comes from behind it.
    let air = |edge: Edge| if edge == seat.edge { GAP } else { AIR };
    let (left, top) = (air(Edge::Left), air(Edge::Top));
    let area = RECT { left: panel.left - unit(left), top: panel.top - unit(top), right: panel.right + unit(air(Edge::Right)), bottom: panel.bottom + unit(air(Edge::Bottom)) };
    (area, (left, top))
}

fn run(shared: &Arc<Shared>, seat: &Seat, fahrenheit: bool) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let module: HINSTANCE = GetModuleHandleW(None)?.into();
        let cursor = LoadCursorW(None, IDC_ARROW)?;
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(answer), hInstance: module, lpszClassName: CLASS, hCursor: cursor, ..Default::default() });
        let how = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW;
        let window = CreateWindowExW(how, CLASS, w!("Computer load"), WS_POPUP, 0, 0, 0, 0, None, None, Some(module), None)?;
        let system = backdrop(window);
        let (area, corner) = place(seat, system);
        let windows = System::now();
        dark(window, !windows.light);
        let mut line = Timeline::default();
        line.moves = windows.moves;
        let mut page = Page::new(look(&windows, system), line.clone(), fahrenheit);
        let known = *lock(&shared.known);
        if known.number > 0 {
            page.news(&known);
        }
        let mut presence = Presence::default();
        presence.enter(0.0, &line);
        let (facts, warmth) = (Arc::new(Mutex::new(None)), Arc::new(AtomicBool::new(false)));
        PANEL.set(Some(Panel {
            window,
            tools: None,
            page,
            known,
            facts: facts.clone(),
            warmth: warmth.clone(),
            shared: shared.clone(),
            access: Access::new(window, WISH, "Computer load"),
            presence,
            clock: Instant::now(),
            scale: seat.scale,
            edge: seat.edge,
            corner,
            system,
            mouse: None,
            down: false,
            dirty: true,
            done: false,
        }));
        let (after, flags) = if is_quiet() { (HWND_BOTTOM, SWP_NOACTIVATE) } else { (HWND_TOPMOST, SET_WINDOW_POS_FLAGS(0)) };
        SetWindowPos(window, Some(after), area.left, area.top, area.right - area.left, area.bottom - area.top, flags)?;
        with(|panel| {
            let size = ((area.right - area.left) as u32, (area.bottom - area.top) as u32);
            panel.tools = Tools::new(window, size, seat.scale).ok();
            // What was loaded until now must not eat up the movement.
            panel.clock = Instant::now();
        });
        shared.panel.store(window.0 as isize, Ordering::Release);
        let _ = ShowWindow(window, if is_quiet() { SW_SHOWNOACTIVATE } else { SW_SHOW });
        if !is_quiet() {
            let _ = SetForegroundWindow(window);
        }
        let asker = survey(window.0 as isize, facts, warmth);

        let mut message = MSG::default();
        let mut wait: Option<Duration> = Some(Duration::ZERO);
        let mut painted = Instant::now();
        loop {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
            let (mut done, mut dirty, mut ready) = (true, false, None);
            with(|panel| (done, dirty, ready) = (panel.done, panel.dirty, panel.tools.as_ref().map(|tools| *tools.ready)));
            if done {
                break;
            }
            let due = dirty || wait.is_some_and(|wait| painted.elapsed() >= wait);
            if due {
                // Only as many frames as the screen can show. Messages do not have to wait for that.
                if let Some(ready) = ready {
                    if MsgWaitForMultipleObjectsEx(Some(&[ready]), 100, QS_ALLINPUT, MWMO_INPUTAVAILABLE) == WAIT_EVENT(WAIT_OBJECT_0.0 + 1) {
                        // Something came in between. It is looked at first, and then this goes on.
                        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                            DispatchMessageW(&message);
                        }
                        if MsgWaitForMultipleObjectsEx(Some(&[ready]), 0, QUEUE_STATUS_FLAGS(0), MWMO_NONE) == WAIT_TIMEOUT {
                            continue;
                        }
                    }
                }
                painted = Instant::now();
                with(|panel| wait = panel.frame());
            } else {
                let rest = wait.map_or(INFINITE, |wait| wait.saturating_sub(painted.elapsed()).as_millis().max(1) as u32);
                MsgWaitForMultipleObjectsEx(None, rest, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
        drop(PANEL.take());
        let _ = DestroyWindow(window);
        if let Some(asker) = asker {
            asker.thread().unpark();
            let _ = asker.join();
        }
        Ok(())
    }
}
