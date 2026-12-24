//! Small pictures. Those of files are made and kept by Windows; those from the internet are fetched
//! once and kept in a folder of ours.

use std::collections::{HashMap, HashSet};
use crate::net;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{E_INVALIDARG, HWND, LPARAM, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_THUMBNAILONLY};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub struct Still {
    pub size: (u32, u32),
    /// BGRA with the colours already multiplied.
    pub pixels: Vec<u8>,
}

/// Most of the time is spent on waiting for a disk or a server, so a few at once are a lot faster.
const WORKERS: usize = 4;
/// Previews in the Workshop can be long animations. Larger than this is not worth it.
const MOST: usize = 12 << 20;
/// After so much it is tried whether the first picture is there already.
const STEP: usize = 128 << 10;
/// This server also makes smaller copies of still pictures.
const SHRINKS: &str = "https://images.steamusercontent.com/";
/// How much is kept of what came from the internet.
const KEPT: u64 = 96 << 20;

/// A file or an address, and how wide the picture should be.
type Wanted = (PathBuf, u32);

#[derive(Default)]
struct Work {
    wanted: Vec<Wanted>,
    /// What is being worked on.
    busy: Vec<Wanted>,
    done: Vec<(Wanted, Option<Still>)>,
    end: bool,
}

struct Shared {
    /// For what came from the internet.
    folder: PathBuf,
    work: Mutex<Work>,
    news: Condvar,
}

pub struct Thumbs {
    shared: Arc<Shared>,
    /// What there is no picture of, so that it is not asked for again and again.
    none: HashSet<Wanted>,
    ready: HashMap<Wanted, Still>,
}

impl Thumbs {
    /// `window` gets `message` when there is something new.
    pub fn new(window: HWND, message: u32, folder: PathBuf) -> Self {
        let shared = Arc::new(Shared { folder, work: Mutex::default(), news: Condvar::new() });
        for index in 0..WORKERS {
            let (its, window) = (shared.clone(), window.0 as isize);
            let _ = std::thread::Builder::new().name("thumbnails".into()).spawn(move || {
                unsafe {
                    let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                }
                if index == 0 {
                    its.clean();
                }
                its.run(window, message);
            });
        }
        Self { shared, none: HashSet::new(), ready: HashMap::new() }
    }

    /// Says what can be seen now, the most important first. What was asked for before is forgotten.
    pub fn want(&self, mut wanted: Vec<Wanted>) {
        wanted.retain(|one| !self.none.contains(one));
        wanted.reverse();
        let mut work = self.shared.work.lock().unwrap_or_else(PoisonError::into_inner);
        wanted.retain(|one| !work.busy.contains(one) && !work.done.iter().any(|(done, _)| done == one));
        if work.wanted != wanted {
            work.wanted = wanted;
            self.shared.news.notify_all();
        }
    }

    /// Takes up what has been finished.
    pub fn collect(&mut self) {
        let done = std::mem::take(&mut self.shared.work.lock().unwrap_or_else(PoisonError::into_inner).done);
        for (wanted, still) in done {
            match still {
                Some(still) => _ = self.ready.insert(wanted, still),
                None => _ = self.none.insert(wanted),
            }
        }
    }

    /// Gives a finished picture away.
    pub fn take(&mut self, file: &Path, wide: u32) -> Option<Still> {
        self.ready.remove(&(file.to_owned(), wide))
    }

    pub fn has_none(&self, file: &Path, wide: u32) -> bool {
        self.none.contains(&(file.to_owned(), wide))
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        self.shared.work.lock().unwrap_or_else(PoisonError::into_inner).end = true;
        self.shared.news.notify_all();
    }
}

impl Shared {
    fn run(&self, window: isize, message: u32) {
        let mut work = self.work.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if work.end {
                return;
            }
            let Some(wanted) = work.wanted.pop() else {
                work = self.news.wait(work).unwrap_or_else(PoisonError::into_inner);
                continue;
            };
            work.busy.push(wanted.clone());
            drop(work);
            let still = match wanted.0.to_str().filter(|name| name.starts_with("https://")) {
                Some(address) => self.fetch(address, wanted.1).ok(),
                None => still(&wanted.0, wanted.1).ok(),
            };
            work = self.work.lock().unwrap_or_else(PoisonError::into_inner);
            work.busy.retain(|one| *one != wanted);
            work.done.push((wanted, still));
            let _ = unsafe { PostMessageW(Some(HWND(window as *mut _)), message, WPARAM(0), LPARAM(0)) };
        }
    }

    fn fetch(&self, address: &str, wide: u32) -> Result<Still> {
        let mut hash = DefaultHasher::new();
        address.hash(&mut hash);
        let file = self.folder.join(format!("{:016x}", hash.finish()));
        if let Some(still) = std::fs::read(&file).ok().and_then(|data| decoded(&data, wide).ok()) {
            return Ok(still);
        }
        let (data, still) = preview(address, wide)?;
        // Without the folder everything works as well, only slower.
        let _ = std::fs::create_dir_all(&self.folder).and_then(|()| std::fs::write(file, data));
        Ok(still)
    }

    /// Removes the oldest pictures if there are too many.
    fn clean(&self) {
        let entries = std::fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let mut files: Vec<_> = entries.filter_map(|entry| Some((entry.metadata().ok()?, entry.path()))).collect();
        files.sort_by_key(|(about, _)| std::cmp::Reverse(about.modified().ok()));
        let mut all = 0;
        for (about, file) in files.iter().filter(|(about, _)| about.is_file()) {
            all += about.len();
            if all > KEPT {
                let _ = std::fs::remove_file(file);
            }
        }
    }
}

/// Gets as little as possible. Most previews in the Workshop are long animations, of which one picture
/// is enough.
fn preview(address: &str, wide: u32) -> Result<(Vec<u8>, Still)> {
    let (mut data, mut early, mut large, mut tries) = (Vec::new(), None, false, 0);
    let got = net::read(address, |piece, all| {
        data.extend_from_slice(piece);
        if data.starts_with(b"GIF8") {
            // Some begin with black. Of those all is needed to find a better picture.
            if tries < 3 && data.len() >= (tries + 1) * STEP {
                tries += 1;
                match picture(&data, 0, wide) {
                    Ok(still) if !is_dark(&still) => early = Some(still),
                    Ok(_) => tries = 3,
                    Err(_) => {}
                }
            }
        } else {
            large = all.is_some_and(|all| all > STEP as u64) && address.starts_with(SHRINKS) && !address.contains('?');
        }
        early.is_none() && !large && data.len() < MOST
    });
    if let Some(still) = early {
        return Ok((data, still));
    }
    if large {
        data = net::get(&format!("{address}?imw={wide}&imh={wide}&ima=fit&impolicy=Letterbox&letterbox=false"), MOST)?;
    } else {
        got?;
    }
    let still = decoded(&data, wide)?;
    Ok((data, still))
}

/// Next to nothing can be seen on it.
fn is_dark(still: &Still) -> bool {
    let bright = still.pixels.chunks_exact(4).step_by(7).filter(|pixel| pixel[..3].iter().any(|part| *part > 40));
    bright.count() * 7 * 25 < still.pixels.len() / 4
}

/// The best picture in the data of a file: the first one, or a later one if that is black.
fn decoded(data: &[u8], wide: u32) -> Result<Still> {
    let first = picture(data, 0, wide)?;
    if !data.starts_with(b"GIF8") || !is_dark(&first) {
        return Ok(first);
    }
    let later = [20, 60].into_iter().filter_map(|index| picture(data, index, wide).ok());
    Ok(later.into_iter().find(|still| !is_dark(still)).unwrap_or(first))
}

/// The picture with this number, or the last one before it.
fn picture(data: &[u8], index: u32, wide: u32) -> Result<Still> {
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(data)?;
        let decoder = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let mut whole = part(&factory, &decoder, 0)?.0;
        if index > 0 {
            let last = index.min(decoder.GetFrameCount()?.saturating_sub(1));
            // Later ones only bring along what is different.
            for index in 1..=last {
                let (piece, (left, top)) = part(&factory, &decoder, index)?;
                for y in 0..piece.size.1.min(whole.size.1.saturating_sub(top)) {
                    for x in 0..piece.size.0.min(whole.size.0.saturating_sub(left)) {
                        let from = (y * piece.size.0 + x) as usize * 4;
                        let to = ((y + top) * whole.size.0 + x + left) as usize * 4;
                        if piece.pixels[from + 3] > 0 {
                            whole.pixels[to..to + 4].copy_from_slice(&piece.pixels[from..from + 4]);
                        }
                    }
                }
            }
        }
        let ((w, h), scale) = (whole.size, (f64::from(wide) / f64::from(whole.size.0)).min(1.0));
        let size = ((f64::from(w) * scale).round().max(1.0) as u32, (f64::from(h) * scale).round().max(1.0) as u32);
        if size == whole.size {
            return Ok(whole);
        }
        let bitmap = factory.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppPBGRA, w * 4, &whole.pixels)?;
        let small = factory.CreateBitmapScaler()?;
        small.Initialize(&bitmap, size.0, size.1, WICBitmapInterpolationModeFant)?;
        let mut pixels = vec![0; size.0 as usize * size.1 as usize * 4];
        small.CopyPixels(std::ptr::null(), size.0 * 4, &mut pixels)?;
        Ok(Still { size, pixels })
    }
}

/// One picture as it is in the file, and where it belongs.
fn part(factory: &IWICImagingFactory, decoder: &IWICBitmapDecoder, index: u32) -> Result<(Still, (u32, u32))> {
    unsafe {
        let frame = decoder.GetFrame(index)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 64 << 20 {
            return Err(E_INVALIDARG.into());
        }
        let place = |name: PCWSTR| {
            let mut value = PROPVARIANT::default();
            let reader = frame.GetMetadataQueryReader().ok()?;
            reader.GetMetadataByName(name, &mut value).ok()?;
            u32::try_from(&value).ok()
        };
        let at = if index == 0 { (0, 0) } else { (place(w!("/imgdesc/Left")).unwrap_or(0), place(w!("/imgdesc/Top")).unwrap_or(0)) };
        let ready = factory.CreateFormatConverter()?;
        ready.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut pixels = vec![0; w as usize * h as usize * 4];
        ready.CopyPixels(std::ptr::null(), w * 4, &mut pixels)?;
        Ok((Still { size: (w, h), pixels }, at))
    }
}

fn still(file: &Path, wide: u32) -> Result<Still> {
    unsafe {
        // The Explorer only knows names with its own kind of slashes.
        let name = HSTRING::from(file.to_string_lossy().replace('/', "\\"));
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&name, None)?;
        let size = SIZE { cx: wide as i32, cy: wide as i32 };
        let image = item.GetImage(size, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK)?;
        let still = pixels(image);
        let _ = DeleteObject(image.into());
        still
    }
}

fn pixels(image: HBITMAP) -> Result<Still> {
    unsafe {
        let mut about = BITMAP::default();
        GetObjectW(image.into(), size_of::<BITMAP>() as i32, Some((&raw mut about).cast()));
        let (wide, high) = (about.bmWidth, about.bmHeight.abs());
        let mut kind = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: wide,
                biHeight: -high,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0; wide as usize * high as usize * 4];
        let screen = GetDC(None);
        let lines = GetDIBits(screen, image, 0, high as u32, Some(pixels.as_mut_ptr().cast()), &mut kind, DIB_RGB_COLORS);
        ReleaseDC(None, screen);
        if lines == 0 || pixels.is_empty() {
            return Err(windows::core::Error::from_thread());
        }
        // Pictures of videos say that they are not there at all.
        if pixels.chunks_exact(4).all(|pixel| pixel[3] == 0) {
            pixels.chunks_exact_mut(4).for_each(|pixel| pixel[3] = 255);
        }
        Ok(Still { size: (wide as u32, high as u32), pixels })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_pictures_are_noticed() {
        let filled = |colour: [u8; 4], bright: usize| {
            let pixels = (0..100 * 100).flat_map(|index| if index % 100 < bright { [200, 90, 30, 255] } else { colour }).collect();
            Still { size: (100, 100), pixels }
        };
        assert!(is_dark(&filled([0, 0, 0, 255], 0)));
        assert!(is_dark(&filled([20, 30, 10, 255], 2)));
        assert!(!is_dark(&filled([0, 0, 0, 255], 20)));
        assert!(!is_dark(&filled([90, 90, 90, 255], 0)));
    }
}
