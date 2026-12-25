//! Has the widgets on the desktop: a window for each, and one thread that paints them.

use crate::draw::{draw, needs, pace, size, Look, Pace, GAP};
use crate::ground::Grounds;
use crate::life::Life;
use lite_core::rules::Run;
use lite_core::settings::{Card, Follow, Shade, Widget, WidgetKind};
use lite_desktop::behind::Place;
use lite_draw::Canvas;
use lite_sources::weather::Place as Town;
use lite_sources::{Needs, Now, Sources, Time};
use lite_style::system::System;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::{w, Interface, Owned, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("LiteEngineWidget");
/// How often to listen while nothing can be heard.
const SILENT: Duration = Duration::from_millis(250);
/// Numbers that are on their way to other ones do not need every picture that a screen can show.
const COUNTS: Duration = Duration::from_millis(33);

/// A widget and where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    pub widget: Widget,
    pub area: RECT,
    /// The whole screen, and the picture that is its wallpaper.
    pub screen: RECT,
    pub behind: Option<PathBuf>,
    /// Pixels for one unit of the widget.
    pub scale: f32,
    /// With `Hold` it is seen but does not move, with `Rest` nobody can see it.
    pub run: Run,
}

/// The grid for widgets of a size: its corner on the upper left, and from one line to the next. A step is
/// a quarter of a small tile and its distance. So tiles meet, and there is still a choice. What does not
/// fit is shared by both sides, so that the edges are the same.
pub fn grid(work: &RECT, scale: f32) -> ((f32, f32), f32) {
    let (gap, step) = (GAP * scale, (crate::draw::UNIT + GAP) * scale / 4.0);
    let start = |from: i32, to: i32| {
        let rest = (to - from) as f32 - 2.0 * gap - crate::draw::UNIT * scale;
        from as f32 + gap + if rest > 0.0 { rest % step / 2.0 } else { 0.0 }
    };
    ((start(work.left, work.right), start(work.top, work.bottom)), step)
}

/// Where a widget lies on the part of a screen that is not covered by the taskbar. On the grid, all of
/// them have the same distance from each other.
pub fn place(widget: &Widget, work: &RECT, scale: f32, keeps: bool) -> RECT {
    let (w, h) = size(widget);
    let scale = scale * f32::from(widget.size) / 100.0;
    let (wide, high) = ((w * scale).round() as i32, (h * scale).round() as i32);
    let (corner, step) = grid(work, scale);
    let along = |from: i32, to: i32, long: i32, at: f32, first: f32| {
        let start = from as f32 + at * (to - from) as f32 - long as f32 / 2.0;
        // The last line is the one that leaves the same distance on the far side.
        let last = ((to as f32 - GAP * scale - long as f32 - first) / step + 0.05).floor().max(0.0);
        let start = if keeps { first + ((start - first) / step).round().clamp(0.0, last) * step } else { start };
        // It stays on the screen as a whole if it fits at all.
        (start.round() as i32).min(to - long).max(from)
    };
    let (left, top) = (along(work.left, work.right, wide, widget.x, corner.0), along(work.top, work.bottom, high, widget.y, corner.1));
    RECT { left, top, right: left + wide, bottom: top + high }
}

impl Pose {
    fn shape(&self) -> (u32, u32) {
        ((self.screen.right - self.screen.left).max(1) as u32, (self.screen.bottom - self.screen.top).max(1) as u32)
    }

    /// The whole screen as the widget sees it.
    fn around(&self) -> (f32, f32, f32, f32) {
        let (w, h) = self.shape();
        let part = |length: i32| length as f32 / self.scale;
        (part(self.screen.left - self.area.left), part(self.screen.top - self.area.top), part(w as i32), part(h as i32))
    }
}

/// What all widgets have in common.
#[derive(Clone, Debug, PartialEq)]
pub struct Common {
    pub moving: bool,
    pub card: Card,
    pub solid: f32,
    pub shade: Shade,
    pub colour: Option<[u8; 3]>,
    pub follow: Follow,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub place: Place,
    pub common: Common,
    pub poses: Vec<Pose>,
}

#[derive(Default)]
struct Wish {
    plan: Option<Plan>,
    /// Something else was put in front of them.
    raise: bool,
    /// The clock was set, the computer has slept, or Windows looks different.
    again: bool,
    /// The weather has changed.
    fresh: bool,
    end: bool,
}

struct Shared {
    wish: Mutex<Wish>,
    news: Owned<HANDLE>,
}

// The handle is only set and waited for, which any thread may do.
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

impl Shared {
    fn wish(&self) -> MutexGuard<'_, Wish> {
        self.wish.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Without widgets there is no thread and nothing on the graphics chip.
#[derive(Default)]
pub struct Stage {
    running: Option<(Arc<Shared>, JoinHandle<()>)>,
}

impl Stage {
    pub fn set(&mut self, plan: Option<Plan>) {
        let Some(plan) = plan.filter(|plan| !plan.poses.is_empty()) else {
            self.end();
            return;
        };
        if self.running.is_none() {
            self.running = start().ok();
        }
        self.change(|wish| {
            let new = wish.plan.as_ref() != Some(&plan);
            wish.plan = Some(plan);
            new
        });
    }

    pub fn is_empty(&self) -> bool {
        self.running.is_none()
    }

    /// Brings them in front of the wallpaper again.
    pub fn raise(&self) {
        self.change(|wish| !std::mem::replace(&mut wish.raise, true));
    }

    /// Paints everything once more, since the time may have jumped.
    pub fn again(&self) {
        self.change(|wish| !std::mem::replace(&mut wish.again, true));
    }

    fn change(&self, how: impl FnOnce(&mut Wish) -> bool) {
        if let Some((shared, _)) = &self.running {
            if how(&mut shared.wish()) {
                let _ = unsafe { SetEvent(*shared.news) };
            }
        }
    }

    fn end(&mut self) -> Option<JoinHandle<()>> {
        self.change(|wish| {
            wish.end = true;
            true
        });
        self.running.take().map(|(_, thread)| thread)
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = self.end().map(JoinHandle::join);
    }
}

fn start() -> Result<(Arc<Shared>, JoinHandle<()>)> {
    let news = unsafe { Owned::new(CreateEventW(None, false, false, None)?) };
    let shared = Arc::new(Shared { wish: Mutex::default(), news });
    let its = shared.clone();
    let thread = std::thread::Builder::new().name("widgets".into()).spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        run(&its);
    })?;
    Ok((shared, thread))
}

/// What all widgets are painted with.
struct Tools {
    device: ID3D11Device,
    layers: IDCompositionDevice,
    to: ID2D1DeviceContext,
    canvas: Canvas,
}

impl Tools {
    fn new() -> Result<Self> {
        let how = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS;
        let make = |kind| {
            let mut device = None;
            unsafe { D3D11CreateDevice(None, kind, HMODULE::default(), how, None, D3D11_SDK_VERSION, Some(&mut device), None, None) }
                .map(|()| device.expect("a device, as there was no error"))
        };
        let device = make(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| make(D3D_DRIVER_TYPE_WARP))?;
        let dxgi: IDXGIDevice1 = device.cast()?;
        unsafe {
            dxgi.SetMaximumFrameLatency(1)?;
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let to = factory.CreateDevice(&dxgi)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            to.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let canvas = Canvas::new(&to.cast()?)?;
            Ok(Self { layers: DCompositionCreateDevice(&dxgi)?, device, to, canvas })
        }
    }
}

struct Pane {
    window: HWND,
    pose: Pose,
    look: Look,
    life: Life,
    chain: IDXGISwapChain1,
    onto: ID2D1Bitmap1,
    _layers: (IDCompositionTarget, IDCompositionVisual),
    /// When it was painted last, and what the clock said then.
    painted: Option<(Instant, Time)>,
}

impl Drop for Pane {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

unsafe extern "system" fn answer(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        // It is only there to be looked at.
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_ERASEBKGND => LRESULT(1),
        _ => DefWindowProcW(window, message, w, l),
    }
}

fn register() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let module = GetModuleHandleW(None).unwrap_or_default();
        let class = WNDCLASSW { lpfnWndProc: Some(answer), hInstance: module.into(), lpszClassName: CLASS, ..Default::default() };
        RegisterClassW(&class);
    });
}

impl Pane {
    fn new(tools: &Tools, place: &Place, pose: Pose, look: Look, now: &Now, moves: bool) -> Result<Self> {
        register();
        let (wide, high) = ((pose.area.right - pose.area.left).max(1), (pose.area.bottom - pose.area.top).max(1));
        unsafe {
            let how = WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT;
            let module = GetModuleHandleW(None)?;
            let window = CreateWindowExW(how, CLASS, None, WS_POPUP, pose.area.left, pose.area.top, wide, high, None, None, Some(module.into()), None)?;
            let made = Self::layers(tools, window, (wide as u32, high as u32));
            let (chain, onto, layers) = match made {
                Ok(made) => made,
                Err(error) => {
                    let _ = DestroyWindow(window);
                    return Err(error);
                }
            };
            let mut life = Life::default();
            life.line.moves = moves;
            let mut pane = Self { window, pose, look, life, chain, onto, _layers: layers, painted: None };
            // Never seen empty.
            pane.paint(tools, now)?;
            place.put(window.0 as isize, &pane.pose.area)?;
            Ok(pane)
        }
    }

    #[allow(clippy::type_complexity)]
    unsafe fn layers(tools: &Tools, window: HWND, size: (u32, u32)) -> Result<(IDXGISwapChain1, ID2D1Bitmap1, (IDCompositionTarget, IDCompositionVisual))> {
        let about = DXGI_SWAP_CHAIN_DESC1 {
            Width: size.0,
            Height: size.1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            ..Default::default()
        };
        let factory: IDXGIFactory2 = tools.device.cast::<IDXGIDevice1>()?.GetAdapter()?.GetParent()?;
        let chain = factory.CreateSwapChainForComposition(&tools.device, &about, None)?;
        let kind = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        let surface: IDXGISurface = chain.GetBuffer(0)?;
        let onto = tools.to.CreateBitmapFromDxgiSurface(&surface, Some(&kind))?;
        let target = tools.layers.CreateTargetForHwnd(window, true)?;
        let visual = tools.layers.CreateVisual()?;
        visual.SetContent(&chain)?;
        target.SetRoot(&visual)?;
        tools.layers.Commit()?;
        Ok((chain, onto, (target, visual)))
    }

    fn moves(&self) -> bool {
        self.look.moving && self.life.line.moves && self.pose.run < Run::Hold
    }

    fn pace(&self) -> Pace {
        pace(self.pose.widget.kind, self.moves())
    }

    /// Something is on its way to its new place, and every picture of the screen shows it.
    fn hurries(&self) -> bool {
        self.pose.run != Run::Rest && self.life.line.running() > 0
    }

    /// How long it is still right as it is. `None` means for ever.
    fn left(&self, silent: bool, now: Instant) -> Option<Duration> {
        if self.pose.run == Run::Rest {
            return None;
        }
        let Some((painted, time)) = self.painted else {
            return Some(Duration::ZERO);
        };
        if self.hurries() {
            return Some(Duration::ZERO);
        }
        // A little more than needed, so that the clock has really moved on.
        let rest = |milli: u32| Duration::from_millis(u64::from(milli) + 3);
        let (second, milli) = (u32::from(time.second), u32::from(time.milli));
        let usual = if self.pose.run == Run::Slow { 2 } else { 1 };
        let lasts = match self.pace() {
            Pace::Moves(_) if silent && self.pose.widget.kind == WidgetKind::Spectrum => SILENT,
            Pace::Moves(count) => Duration::from_secs(1) / u32::from(count) * usual,
            // A minute goes by from one edge of the graph to the other.
            Pace::Glides => Duration::from_secs_f32((15.0 / (self.pose.area.right - self.pose.area.left).max(1) as f32).clamp(0.04, 0.25)) * usual,
            Pace::Second => rest(1000 - milli),
            Pace::Minute => rest(60_000 - second * 1000 - milli),
            Pace::Never => Duration::MAX,
        };
        let lasts = if self.life.counts { lasts.min(COUNTS) } else { lasts };
        (lasts != Duration::MAX).then(|| lasts.saturating_sub(now - painted))
    }

    fn paint(&mut self, tools: &Tools, now: &Now) -> Result<()> {
        let begun = Instant::now();
        self.life.frame(self.painted.map_or(0.0, |(before, _)| (begun - before).as_secs_f64()));
        let look = Look { moving: self.moves(), ..self.look.clone() };
        unsafe {
            tools.to.SetTarget(&self.onto);
            tools.to.SetDpi(96.0 * self.pose.scale, 96.0 * self.pose.scale);
            tools.to.BeginDraw();
            tools.to.Clear(Some(&D2D1_COLOR_F::default()));
            draw(&tools.canvas, &self.pose.widget, &look, self.pose.around(), now, &mut self.life);
            tools.to.EndDraw(None, None)?;
            tools.to.SetTarget(None);
            self.chain.Present(0, DXGI_PRESENT(0)).ok()?;
        }
        self.painted = Some((begun, now.time));
        Ok(())
    }
}

/// How a widget looks on its screen, with the wallpaper that is there.
fn look(common: &Common, pose: &Pose, system: &System, grounds: &mut Grounds) -> Look {
    let light = match common.shade {
        Shade::Auto => system.light,
        Shade::Light => true,
        Shade::Dark => false,
    };
    let card = pose.widget.card.unwrap_or(common.card);
    // The user can tell Windows not to show anything through something else.
    let card = if card == Card::Glass && !system.clear { Card::Solid } else { card };
    let wallpaper = card == Card::Glass || common.colour.is_none() && common.follow == Follow::Wallpaper;
    let ground = pose.behind.as_ref().filter(|_| wallpaper).and_then(|file| grounds.of(file, pose.shape(), light));
    let own = ground.as_ref().and_then(|ground| ground.colour).filter(|_| common.follow == Follow::Wallpaper);
    Look {
        light,
        accent: common.colour.or(own).unwrap_or(system.accent),
        card,
        solid: common.solid,
        ground: ground.map(|ground| ground.picture).filter(|_| card == Card::Glass),
        moving: common.moving,
    }
}

/// What the thread of the widgets knows.
struct Scene {
    tools: Option<Tools>,
    panes: Vec<Pane>,
    plan: Option<Plan>,
    system: System,
    grounds: Grounds,
    sources: Sources,
    now: Now,
}

impl Scene {
    /// The widgets as they are to be, with as little change as possible.
    fn arrange(&mut self, plan: &Plan) -> Result<()> {
        if self.plan.as_ref().is_none_or(|before| before.place != plan.place) {
            self.panes.clear();
        }
        if self.tools.is_none() {
            self.tools = Some(Tools::new()?);
        }
        let tools = self.tools.as_ref().expect("tools, as they were just made");
        let moves = self.system.moves && !self.system.saves_battery;
        let mut before: Vec<Option<Pane>> = self.panes.drain(..).map(Some).collect();
        for (index, pose) in plan.poses.iter().enumerate() {
            let look = look(&plan.common, pose, &self.system, &mut self.grounds);
            let size = |area: &RECT| (area.right - area.left, area.bottom - area.top);
            let known = before.get_mut(index).and_then(|pane| pane.take_if(|pane| size(&pane.pose.area) == size(&pose.area)));
            self.panes.push(match known {
                Some(mut pane) => {
                    if pane.pose.area != pose.area {
                        plan.place.put(pane.window.0 as isize, &pose.area)?;
                    }
                    if pane.pose.widget.kind != pose.widget.kind || pane.pose.widget.measure != pose.widget.measure {
                        pane.life = Life::default();
                    }
                    // What it knows about the wallpaper can have changed without its place.
                    (pane.pose, pane.look, pane.life.line.moves, pane.painted) = (pose.clone(), look, moves, None);
                    pane
                }
                None => Pane::new(tools, &plan.place, pose.clone(), look, &self.now, moves)?,
            });
        }
        Ok(())
    }

    fn follow(&mut self, plan: Plan, wake: &Arc<dyn Fn() + Send + Sync>) -> Result<()> {
        let seen = || plan.poses.iter().filter(|pose| pose.run != Run::Rest).map(|pose| &pose.widget);
        self.sources.set(seen().fold(Needs::default(), |all, widget| all.and(needs(widget))), &mut self.now);
        let mut towns: Vec<Town> = Vec::new();
        for town in seen().filter(|widget| widget.kind == WidgetKind::Weather).filter_map(|widget| widget.town.as_ref()) {
            let town = Town { latitude: town.latitude, longitude: town.longitude };
            if !towns.contains(&town) {
                towns.push(town);
            }
        }
        self.sources.set_places(towns, wake.clone());
        // Before the first picture, so that no widget begins with nothing.
        self.sources.refresh(&mut self.now, false);
        let result = self.arrange(&plan);
        self.plan = Some(plan);
        result
    }

    /// Paints what is due, and says how long the rest can wait.
    fn paint(&mut self) -> Result<Option<Duration>> {
        let Some(tools) = &self.tools else {
            return Ok(None);
        };
        let (soon, at, silent) = (Duration::from_millis(4), Instant::now(), self.sources.is_silent());
        let due = |pane: &Pane| pane.left(silent, at).is_some_and(|left| left <= soon);
        if self.panes.iter().any(due) {
            let hears = self.panes.iter().any(|pane| matches!(pane.pace(), Pace::Moves(_)) && pane.pose.widget.kind == WidgetKind::Spectrum);
            self.sources.refresh(&mut self.now, hears);
            for pane in self.panes.iter_mut().filter(|pane| due(pane)) {
                pane.paint(tools, &self.now)?;
            }
        }
        let (silent, at) = (self.sources.is_silent(), Instant::now());
        Ok(self.panes.iter().filter_map(|pane| pane.left(silent, at)).min())
    }
}

fn run(shared: &Arc<Shared>) {
    let mut scene = Scene {
        tools: None,
        panes: Vec::new(),
        plan: None,
        system: System::now(),
        grounds: Grounds::default(),
        sources: Sources::default(),
        now: Now::default(),
    };
    let its = shared.clone();
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        its.wish().fresh = true;
        let _ = unsafe { SetEvent(*its.news) };
    });
    let timer = unsafe { CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0) };
    let Ok(timer) = timer.map(|timer| unsafe { Owned::new(timer) }) else {
        return;
    };
    loop {
        let (mut new, raise, again, fresh) = {
            let mut wish = shared.wish();
            if wish.end {
                break;
            }
            let new = wish.plan.clone().filter(|new| scene.plan.as_ref() != Some(new));
            (new, std::mem::take(&mut wish.raise), std::mem::take(&mut wish.again), std::mem::take(&mut wish.fresh))
        };
        if again {
            // Everything is looked at again, also what the user has set in Windows.
            scene.system = System::now();
            new = new.or_else(|| scene.plan.clone());
        }
        let mut result = Ok(());
        if let Some(new) = new {
            result = scene.follow(new, &wake);
        } else if let Some(plan) = scene.plan.as_ref().filter(|_| raise) {
            result = scene.panes.iter().try_for_each(|pane| plan.place.put(pane.window.0 as isize, &pane.pose.area));
        }
        if fresh {
            scene.panes.iter_mut().filter(|pane| pane.pose.widget.kind == WidgetKind::Weather).for_each(|pane| pane.painted = None);
        }
        let wait = match result.and_then(|()| scene.paint()) {
            Ok(wait) => wait,
            Err(_) => {
                // The graphics chip was lost, or the desktop. Everything is made again in a moment.
                scene.panes.clear();
                (scene.tools, scene.plan) = (None, None);
                Some(Duration::from_secs(1))
            }
        };
        unsafe {
            let hurries = scene.panes.iter().any(Pane::hurries);
            // Until the screen shows the next picture, and not longer.
            if !hurries || DwmFlush().is_err() {
                match wait {
                    Some(wait) => {
                        let wait = if hurries { wait.max(Duration::from_millis(8)) } else { wait };
                        let ticks = -((wait.as_nanos() / 100) as i64).max(1);
                        let _ = SetWaitableTimer(*timer, &ticks, 0, None, None, false);
                    }
                    None => _ = CancelWaitableTimer(*timer),
                }
                MsgWaitForMultipleObjectsEx(Some(&[*shared.news, *timer]), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: RECT = RECT { left: 1920, top: 0, right: 3840, bottom: 1040 };

    #[test]
    fn a_widget_stays_on_its_screen() {
        let area = |x, y, percent, scale| place(&Widget { x, y, size: percent, ..Widget::default() }, &WORK, scale, false);
        let middle = area(0.5, 0.5, 100, 1.0);
        assert_eq!((middle.left + middle.right, middle.top + middle.bottom), (2 * 2880, 1040));
        assert_eq!(area(0.0, 0.0, 100, 1.0), RECT { left: 1920, top: 0, right: 1920 + 324, bottom: 156 });
        assert_eq!(area(1.0, 1.0, 200, 1.5), RECT { left: 3840 - 972, top: 1040 - 468, right: 3840, bottom: 1040 });
    }

    #[test]
    fn on_the_grid_all_have_the_same_distance() {
        // Two that were put down nearly beside each other.
        let at = |left: f32, top: f32| Widget { kind: WidgetKind::Hands, x: (left + 78.0) / 1920.0, y: (top + 78.0) / 1040.0, ..Widget::default() };
        let (one, other) = (place(&at(15.0, 8.0), &WORK, 1.0, true), place(&at(175.0, 21.0), &WORK, 1.0, true));
        assert_eq!((one.left - 1920, one.top), (21, 22));
        // On the other side it is as far from the edge.
        let last = place(&Widget { x: 1.0, y: 1.0, ..at(0.0, 0.0) }, &WORK, 1.0, true);
        assert_eq!((3840 - last.right, 1040 - last.bottom), (21, 22));
        assert_eq!((other.left - one.right, other.top - one.top), (GAP as i32, 0));
        // And what has a place on the grid keeps it.
        let back = |area: RECT| Widget { x: ((area.left + area.right) as f32 / 2.0 - 1920.0) / 1920.0, y: (area.top + area.bottom) as f32 / 2.0 / 1040.0, ..at(0.0, 0.0) };
        assert_eq!(place(&back(other), &WORK, 1.0, true), other);
    }
}
