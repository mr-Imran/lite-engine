//! Paints every widget in every size on one picture, to look at all of them together:
//! `sheet <picture to write> <wallpaper> [light] [none|solid] [empty] [scale]`

use lite_core::settings::{Card, Format, Measure, Task, Widget, WidgetKind};
use lite_desktop::small::still;
use lite_widgets::{draw, formats, size, Canvas, Cover, Grounds, Life, Look, Now, Song, GAP, KINDS};
use std::path::Path;
use std::sync::Arc;
use windows::core::{Interface, Result, HSTRING};
use windows::Win32::Foundation::GENERIC_WRITE;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;

/// How wide the picture is, without scaling.
const WIDE: f32 = 1720.0;

fn all() -> Vec<Widget> {
    let mut all = Vec::new();
    for kind in KINDS {
        for format in formats(kind) {
            let task = |text: &str, done| Task { text: text.into(), done };
            let mut widget = Widget { kind, format: Some(*format), ..Widget::default() };
            if kind == WidgetKind::Note {
                (widget.title, widget.text) = ("Shopping".into(), "Coffee beans, oat milk and something green. Ask Mia about the cake for Saturday.".into());
            }
            if kind == WidgetKind::Tasks {
                widget.title = "Today".into();
                widget.tasks = vec![task("Water the plants", true), task("Call the dentist", false), task("Back up photos", false), task("Send the invoice", true), task("Book the train", false)];
            }
            all.push(widget.clone());
            if kind == WidgetKind::Meter {
                widget.measure = if *format == Format::Small { Measure::Memory } else { Measure::Disk };
                all.push(widget);
            }
        }
    }
    all
}

/// The next free place, from left to right and from top to bottom.
fn spread(widgets: &[Widget]) -> (Vec<(f32, f32)>, f32) {
    let step = 156.0 + GAP;
    let columns = ((WIDE - GAP) / step) as usize;
    let mut taken = vec![vec![false; columns]; 40];
    let mut places = Vec::new();
    let mut high = 0;
    for widget in widgets {
        let (w, h) = size(widget);
        let (w, h) = (((w + GAP) / step) as usize, ((h + GAP) / step) as usize);
        let free = |taken: &Vec<Vec<bool>>, x: usize, y: usize| x + w <= columns && (y..y + h).all(|y| (x..x + w).all(|x| !taken[y][x]));
        let (x, y) = (0..38).flat_map(|y| (0..columns).map(move |x| (x, y))).find(|(x, y)| free(&taken, *x, *y)).expect("a free place");
        (y..y + h).for_each(|y| (x..x + w).for_each(|x| taken[y][x] = true));
        high = high.max(y + h);
        places.push((GAP + step * x as f32, GAP + step * y as f32));
    }
    (places, GAP + step * high as f32)
}

fn cover(file: &Path, wide: u32, number: u64) -> Option<Arc<Cover>> {
    let still = still(file, wide).ok()?;
    Some(Arc::new(Cover { number, size: still.size, pixels: still.pixels }))
}

fn main() -> Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [to, wallpaper, words @ ..] = arguments.as_slice() else {
        println!("sheet <picture to write> <wallpaper> [light] [none|solid] [empty] [scale]");
        return Ok(());
    };
    let has = |word: &str| words.iter().any(|one| one == word);
    let scale = words.iter().find_map(|word| word.parse::<f32>().ok()).unwrap_or(1.0);
    let wallpaper = Path::new(wallpaper);
    let mut widgets = all();
    if has("empty") {
        widgets.iter_mut().for_each(|widget| (widget.title, widget.text, widget.tasks) = Default::default());
    }
    let (places, high) = spread(&widgets);
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let pictures: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let (w, h) = ((WIDE * scale) as u32, (high * scale) as u32);
        let bitmap = pictures.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
        let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let kind = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0 * scale,
            dpiY: 96.0 * scale,
            ..Default::default()
        };
        let target = factory.CreateWicBitmapRenderTarget(&bitmap, &kind)?;
        target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let canvas = Canvas::new(&target.cast()?)?;
        let light = has("light");
        let ground = Grounds::default().of(wallpaper, (w, h), light);
        let card = if has("none") { Card::Nothing } else if has("solid") { Card::Solid } else { Card::Glass };
        let look = Look { light, card, ground: ground.map(|ground| ground.picture), ..Look::default() };
        let mut now = if has("empty") { Now { time: lite_widgets::Time::here(), ..Now::default() } } else { Now::sample(1234.5) };
        if !has("empty") {
            now.song = Song { title: "A Walk Through the Quiet Hours".into(), artist: "Example Artist".into(), plays: true, at: 83.0, length: 214.0, cover: cover(wallpaper, 256, 7) };
        }
        target.BeginDraw();
        target.Clear(None);
        if let Some(back) = cover(wallpaper, 1920, 8) {
            canvas.cover(&back, (0.0, 0.0, WIDE, high), 0.0);
        }
        for (widget, (x, y)) in widgets.iter().zip(places) {
            canvas.moved(1.0, 1.0, (0.0, 0.0), (x, y), || draw(&canvas, widget, &look, (-x, -y, WIDE, high), &now, &mut Life::still()));
        }
        target.EndDraw(None, None)?;
        let stream = pictures.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(to.as_str()), GENERIC_WRITE.0)?;
        let encoder = pictures.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.expect("a frame, as there was no error");
        frame.Initialize(None)?;
        frame.WriteSource(&bitmap, std::ptr::null())?;
        frame.Commit()?;
        encoder.Commit()?;
    }
    println!("{} widgets", widgets.len());
    Ok(())
}
