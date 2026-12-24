//! Has the widgets on the desktop: a window for each, and one thread that paints them.

use crate::canvas::Canvas;
use crate::draw::{draw, needs, pace, size, Needs, Pace};
use crate::gather::Sources;
use crate::now::{Now, Time};
use lite_core::rules::Run;
use lite_core::settings::{Widget, WidgetKind};
use lite_desktop::behind::Place;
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
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("LiteEngineWidget");
/// How often to listen while nothing can be heard.
const SILENT: Duration = Duration::from_millis(250);

/// A widget and where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    pub widget: Widget,
    pub area: RECT,
    /// Pixels for one unit of the widget.
    pub scale: f32,
    /// With `Hold` it is seen but does not move, with `Rest` nobody can see it.
    pub run: Run,
}

impl Pose {
    /// `work` is the screen without the taskbar.
    pub fn new(widget: &Widget, work: &RECT, scale: f32, run: Run) -> Self {
        let scale = scale * f32::from(widget.size) / 100.0;
        let (w, h) = size(widget.kind);
        let (wide, high) = ((w * scale).round() as i32, (h * scale).round() as i32);
        // It stays on the screen as a whole if it fits at all.
        let place = |from: i32, to: i32, long: i32, at: f32| {
            let start = from + (at * (to - from) as f32) as i32 - long / 2;
            start.min(to - long).max(from)
        };
        let (left, top) = (place(work.left, work.right, wide, widget.x), place(work.top, work.bottom, high, widget.y));
        Self { widget: widget.clone(), area: RECT { left, top, right: left + wide, bottom: top + high }, scale, run }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub place: Place,
    pub moving: bool,
    pub poses: Vec<Pose>,
}

#[derive(Default)]
struct Wish {
    plan: Option<Plan>,
    /// Something else was put in front of them.
    raise: bool,
    /// The clock was set, or the computer has slept.
    again: bool,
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
    fn new(tools: &Tools, place: &Place, pose: Pose) -> Result<Self> {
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
            let mut pane = Self { window, pose, chain, onto, _layers: layers, painted: None };
            // Never seen empty.
            pane.paint(tools, &Now { time: Time::here(), ..Now::default() }).and_then(|()| {
                pane.painted = None;
                place.put(window.0 as isize, &pane.pose.area)
            })?;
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

    fn pace(&self, moving: bool) -> Pace {
        pace(self.pose.widget.kind, moving && self.pose.run < Run::Hold)
    }

    /// How long it is still right as it is. `None` means for ever.
    fn left(&self, moving: bool, silent: bool, now: Instant) -> Option<Duration> {
        if self.pose.run == Run::Rest {
            return None;
        }
        let Some((painted, time)) = self.painted else {
            return Some(Duration::ZERO);
        };
        // A little more than needed, so that the clock has really moved on.
        let rest = |milli: u32| Duration::from_millis(u64::from(milli) + 3);
        let (second, milli) = (u32::from(time.second), u32::from(time.milli));
        let lasts = match self.pace(moving) {
            Pace::Moves(_) if silent && self.pose.widget.kind == WidgetKind::Spectrum => SILENT,
            Pace::Moves(count) => Duration::from_secs(1) / u32::from(count) * if self.pose.run == Run::Slow { 2 } else { 1 },
            Pace::Second => rest(1000 - milli),
            Pace::Minute => rest(60_000 - second * 1000 - milli),
            Pace::Never => return None,
        };
        Some(lasts.saturating_sub(now - painted))
    }

    fn paint(&mut self, tools: &Tools, now: &Now) -> Result<()> {
        unsafe {
            tools.to.SetTarget(&self.onto);
            tools.to.SetDpi(96.0 * self.pose.scale, 96.0 * self.pose.scale);
            tools.to.BeginDraw();
            tools.to.Clear(Some(&D2D1_COLOR_F::default()));
            draw(&tools.canvas, &self.pose.widget, now);
            tools.to.EndDraw(None, None)?;
            tools.to.SetTarget(None);
            self.chain.Present(0, DXGI_PRESENT(0)).ok()?;
        }
        self.painted = Some((Instant::now(), now.time));
        Ok(())
    }
}

/// The widgets as they are to be, with as little change as possible.
fn arrange(panes: &mut Vec<Pane>, tools: &Tools, plan: &Plan, moved: bool) -> Result<()> {
    if moved {
        panes.clear();
    }
    let mut before: Vec<Option<Pane>> = panes.drain(..).map(Some).collect();
    for (index, pose) in plan.poses.iter().enumerate() {
        let size = |area: &RECT| (area.right - area.left, area.bottom - area.top);
        let known = before.get_mut(index).and_then(|pane| pane.take_if(|pane| size(&pane.pose.area) == size(&pose.area)));
        panes.push(match known {
            Some(mut pane) => {
                if pane.pose != *pose {
                    if pane.pose.area != pose.area {
                        plan.place.put(pane.window.0 as isize, &pose.area)?;
                    }
                    pane.painted = None;
                    pane.pose = pose.clone();
                }
                pane
            }
            None => Pane::new(tools, &plan.place, pose.clone())?,
        });
    }
    Ok(())
}

fn run(shared: &Shared) {
    let mut tools: Option<Tools> = None;
    let mut panes: Vec<Pane> = Vec::new();
    let mut plan: Option<Plan> = None;
    let (mut sources, mut now) = (Sources::default(), Now::default());
    let timer = unsafe { CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0) };
    let Ok(timer) = timer.map(|timer| unsafe { Owned::new(timer) }) else {
        return;
    };
    loop {
        let (new, raise, again) = {
            let mut wish = shared.wish();
            if wish.end {
                break;
            }
            let new = wish.plan.clone().filter(|new| plan.as_ref() != Some(new));
            (new, std::mem::take(&mut wish.raise), std::mem::take(&mut wish.again))
        };
        let mut result = Ok(());
        if let Some(new) = new {
            let mut all = Needs::default();
            for of in new.poses.iter().filter(|pose| pose.run != Run::Rest).map(|pose| needs(pose.widget.kind)) {
                (all.loads, all.net, all.sound, all.song) = (all.loads || of.loads, all.net || of.net, all.sound || of.sound, all.song || of.song);
            }
            sources.set(all, &mut now);
            let moved = plan.as_ref().is_none_or(|plan| plan.place != new.place);
            if tools.is_none() {
                tools = Tools::new().ok();
            }
            result = tools.as_ref().map_or(Err(E_FAIL.into()), |tools| arrange(&mut panes, tools, &new, moved));
            plan = Some(new);
        } else if raise {
            if let Some(plan) = &plan {
                result = panes.iter().try_for_each(|pane| plan.place.put(pane.window.0 as isize, &pane.pose.area));
            }
        }
        if again {
            panes.iter_mut().for_each(|pane| pane.painted = None);
        }
        let mut wait = None;
        if let (Some(tools), Some(plan), Ok(())) = (&tools, &plan, &result) {
            let soon = Duration::from_millis(4);
            let at = Instant::now();
            let due = |pane: &Pane, silent| pane.left(plan.moving, silent, at).is_some_and(|left| left <= soon);
            let silent = sources.is_silent();
            if panes.iter().any(|pane| due(pane, silent)) {
                let hears = panes.iter().any(|pane| matches!(pane.pace(plan.moving), Pace::Moves(_)) && pane.pose.widget.kind == WidgetKind::Spectrum);
                sources.refresh(&mut now, hears);
                result = panes.iter_mut().filter(|pane| due(pane, silent)).try_for_each(|pane| pane.paint(tools, &now));
            }
            let (silent, at) = (sources.is_silent(), Instant::now());
            wait = panes.iter().filter_map(|pane| pane.left(plan.moving, silent, at)).min();
        }
        if result.is_err() {
            // The graphics chip was lost, or the desktop. Everything is made again in a moment.
            panes.clear();
            (tools, plan, wait) = (None, None, Some(Duration::from_secs(1)));
        }
        unsafe {
            match wait {
                Some(wait) => {
                    let ticks = -((wait.as_nanos() / 100) as i64).max(1);
                    let _ = SetWaitableTimer(*timer, &ticks, 0, None, None, false);
                }
                None => _ = CancelWaitableTimer(*timer),
            }
            MsgWaitForMultipleObjectsEx(Some(&[*shared.news, *timer]), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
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

    #[test]
    fn a_widget_stays_on_its_screen() {
        let work = RECT { left: 1920, top: 0, right: 3840, bottom: 1040 };
        let area = |x, y, percent, scale| Pose::new(&Widget { x, y, size: percent, ..Widget::default() }, &work, scale, Run::Play).area;
        let middle = area(0.5, 0.5, 100, 1.0);
        assert_eq!((middle.left + middle.right, middle.top + middle.bottom), (2 * 2880, 1040));
        assert_eq!(area(0.0, 0.0, 100, 1.0), RECT { left: 1920, top: 0, right: 2300, bottom: 140 });
        assert_eq!(area(1.0, 1.0, 200, 1.5), RECT { left: 3840 - 1140, top: 1040 - 420, right: 3840, bottom: 1040 });
    }
}
