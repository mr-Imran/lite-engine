//! Program icons, large enough to be sharp under the pointer.

use crate::win::to_wide;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::path::{Path, PathBuf};
use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::{GENERIC_READ, HWND, LPARAM, PROPERTYKEY, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::Graphics::Imaging::{
    GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand, CLSID_WICImagingFactory, IWICImagingFactory};
use windows::Win32::System::Com::{CoTaskMemFree, CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::PropertiesSystem::PSGetPropertyKeyFromName;
use windows::Win32::UI::Shell::{
    IShellItem, IShellItem2, IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetClassLongPtrW, PrivateExtractIconsW, SendMessageTimeoutW, GCLP_HICON, HICON, ICON_BIG,
    SMTO_ABORTIFHUNG, WM_GETICON,
};

/// A square picture: BGRA with the colours multiplied by their alpha.
#[derive(Debug)]
pub(crate) struct Icon {
    pub(crate) id: u64,
    pub(crate) side: u32,
    pub(crate) pixels: Vec<u8>,
}

impl Icon {
    pub(crate) fn new(side: u32, pixels: Vec<u8>) -> Arc<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Arc::new(Self { id: NEXT.fetch_add(1, Ordering::Relaxed), side, pixels })
    }

    /// Keeps at most `most` pixels per side.
    fn limited(side: u32, pixels: Vec<u8>, most: u32) -> Arc<Self> {
        if side > most {
            Self::new(most, shrink(&pixels, side, most))
        } else {
            Self::new(side, pixels)
        }
    }
}

/// Scales a square picture down; every new pixel is the average of what it covers.
pub(crate) fn shrink(pixels: &[u8], from: u32, to: u32) -> Vec<u8> {
    let (from, to) = (from as usize, to.max(1) as usize);
    let step = from as f32 / to as f32;
    // For each new pixel: the old ones it covers, and how much of each.
    let shares: Vec<Vec<(usize, f32)>> = (0..to)
        .map(|index| {
            let (begin, end) = (index as f32 * step, (index + 1) as f32 * step);
            let covered = begin as usize..(end.ceil() as usize).min(from);
            covered.map(|old| (old, (end.min(old as f32 + 1.0) - begin.max(old as f32)) / step)).collect()
        })
        .collect();
    let mut rows = vec![0.0f32; from * to * 4];
    for y in 0..from {
        for (x, shares) in shares.iter().enumerate() {
            for (old, share) in shares {
                for part in 0..4 {
                    rows[(y * to + x) * 4 + part] += f32::from(pixels[(y * from + old) * 4 + part]) * share;
                }
            }
        }
    }
    let mut out = vec![0u8; to * to * 4];
    let mut line = vec![0.0f32; to * 4];
    for (y, shares) in shares.iter().enumerate() {
        line.fill(0.0);
        for (old, share) in shares {
            for (sum, value) in line.iter_mut().zip(&rows[old * to * 4..]) {
                *sum += value * share;
            }
        }
        for (new, value) in out[y * to * 4..].iter_mut().zip(&line) {
            *new = value.round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

/// Windows puts icons that only exist in small in the middle of a large empty picture.
fn crop(side: u32, pixels: Vec<u8>) -> (u32, Vec<u8>) {
    let wide = side as usize;
    let mut seen: Option<(usize, usize, usize, usize)> = None;
    // Around some of them it draws a thin frame, which does not count.
    let rim = wide / 32;
    let inner = rim..wide.saturating_sub(rim);
    for (index, pixel) in pixels.chunks_exact(4).enumerate() {
        let (x, y) = (index % wide, index / wide);
        if pixel[3] > 8 && inner.contains(&x) && inner.contains(&y) {
            let area = seen.unwrap_or((x, y, x, y));
            seen = Some((area.0.min(x), area.1.min(y), area.2.max(x), area.3.max(y)));
        }
    }
    let Some((left, top, right, bottom)) = seen else {
        return (side, pixels);
    };
    let used = (right - left + 1).max(bottom - top + 1);
    let Some(small) = [16, 24, 32, 48, 64, 96].into_iter().find(|size| *size >= used).filter(|size| size * 2 <= wide) else {
        return (side, pixels);
    };
    let from = |low: usize, high: usize| (low + high).div_ceil(2).saturating_sub(small / 2).min(wide - small);
    let (x, y) = (from(left, right), from(top, bottom));
    let rows = (y..y + small).flat_map(|row| pixels[(row * wide + x) * 4..(row * wide + x + small) * 4].iter().copied());
    let cropped = rows.collect();
    (small as u32, cropped)
}

/// Some icons arrive with plain colours, others already multiplied.
fn multiply(pixels: &mut [u8]) {
    if pixels.chunks_exact(4).any(|pixel| pixel[..3].iter().any(|part| *part > pixel[3])) {
        for pixel in pixels.chunks_exact_mut(4) {
            let alpha = u16::from(pixel[3]);
            for part in &mut pixel[..3] {
                *part = ((u16::from(*part) * alpha + 127) / 255) as u8;
            }
        }
    }
}

fn from_bitmap(bitmap: HBITMAP) -> Option<(u32, Vec<u8>)> {
    unsafe {
        let mut about = BITMAP::default();
        let size = std::mem::size_of::<BITMAP>() as i32;
        if GetObjectW(bitmap.into(), size, Some((&mut about as *mut BITMAP).cast::<c_void>())) == 0 {
            return None;
        }
        let side = about.bmWidth;
        if side <= 0 || side != about.bmHeight.abs() || side > 512 || about.bmBitsPixel != 32 {
            return None;
        }
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: side,
                biHeight: -side,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (side * side * 4) as usize];
        let screen = GetDC(None);
        let into = Some(pixels.as_mut_ptr().cast());
        let lines = GetDIBits(screen, bitmap, 0, side as u32, into, &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, screen);
        if lines != side || pixels.chunks_exact(4).all(|pixel| pixel[3] == 0) {
            return None;
        }
        multiply(&mut pixels);
        Some((side as u32, pixels))
    }
}

fn pictures() -> Option<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.ok()
}

fn from_file(file: &Path) -> Option<(u32, Vec<u8>)> {
    let file = to_wide(&file.to_string_lossy());
    unsafe {
        let factory = pictures()?;
        let name = PCWSTR(file.as_ptr());
        let decoder = factory.CreateDecoderFromFilename(name, None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let plain = factory.CreateFormatConverter().ok()?;
        let format = &GUID_WICPixelFormat32bppPBGRA;
        plain.Initialize(&frame, format, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let (mut wide, mut high) = (0, 0);
        plain.GetSize(&mut wide, &mut high).ok()?;
        if wide != high || !(16..=512).contains(&wide) {
            return None;
        }
        let mut pixels = vec![0u8; (wide * wide * 4) as usize];
        plain.CopyPixels(std::ptr::null(), wide * 4, &mut pixels).ok()?;
        Some((wide, pixels))
    }
}

/// The largest logo without a coloured plate behind it, of the files that belong to `stem`.
fn best_logo(names: &[String], stem: &str) -> Option<String> {
    let size = |name: &str| -> Option<u32> {
        let rest = name.strip_prefix(stem)?.strip_prefix(".targetsize-")?.strip_suffix(".png")?;
        rest.strip_suffix("_altform-unplated")?.parse().ok()
    };
    names.iter().filter_map(|name| Some((size(name)?, name))).max_by_key(|(size, _)| *size).map(|(_, name)| name.clone())
}

/// Apps from the Store keep their logo in files; Windows would hand it out as a small tile.
fn store_logo(item: &IShellItem) -> Option<(u32, Vec<u8>)> {
    let item: IShellItem2 = item.cast().ok()?;
    let part = |name: PCWSTR| unsafe {
        let mut key = PROPERTYKEY::default();
        PSGetPropertyKeyFromName(name, &mut key).ok()?;
        let text = item.GetString(&key).ok()?;
        let found = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast()));
        found.filter(|text| !text.is_empty())
    };
    let package = part(w!("System.AppUserModel.PackageInstallPath"))?;
    let logo = PathBuf::from(package).join(part(w!("System.Tile.SmallLogoPath"))?);
    let folder = logo.parent()?;
    let names = std::fs::read_dir(folder).ok()?.flatten().map(|entry| entry.file_name().to_string_lossy().into_owned());
    let best = best_logo(&names.collect::<Vec<_>>(), &logo.file_stem()?.to_string_lossy())?;
    from_file(&folder.join(best))
}

/// The icon of a shortcut, a program or an entry in the list of programs.
pub(crate) fn of_item(item: &IShellItem, most: u32) -> Option<Arc<Icon>> {
    if let Some((side, pixels)) = store_logo(item) {
        return Some(Icon::limited(side, pixels, most));
    }
    let factory: IShellItemImageFactory = item.cast().ok()?;
    let bitmap = unsafe { factory.GetImage(SIZE { cx: 256, cy: 256 }, SIIGBF_ICONONLY) }.ok()?;
    let found = from_bitmap(bitmap);
    unsafe {
        let _ = DeleteObject(bitmap.into());
    }
    let (side, pixels) = found?;
    let (side, pixels) = crop(side, pixels);
    Some(Icon::limited(side, pixels, most))
}

pub(crate) fn of_name(name: &str, most: u32) -> Option<Arc<Icon>> {
    let name = to_wide(name);
    let item: IShellItem = unsafe { SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None) }.ok()?;
    of_item(&item, most)
}

fn of_handle(icon: HICON, most: u32) -> Option<Arc<Icon>> {
    unsafe {
        let factory = pictures()?;
        let plain = factory.CreateFormatConverter().ok()?;
        let picture = factory.CreateBitmapFromHICON(icon).ok()?;
        let format = &GUID_WICPixelFormat32bppPBGRA;
        plain.Initialize(&picture, format, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let (mut wide, mut high) = (0, 0);
        plain.GetSize(&mut wide, &mut high).ok()?;
        let mut pixels = vec![0u8; (wide * high * 4) as usize];
        plain.CopyPixels(std::ptr::null(), wide * 4, &mut pixels).ok()?;
        (wide == high).then(|| Icon::limited(wide, pixels, most))
    }
}

/// An icon as programs write it down for the taskbar: `file,number`.
pub(crate) fn of_resource(resource: &str, most: u32) -> Option<Arc<Icon>> {
    let (file, index) = match resource.rsplit_once(',') {
        Some((file, index)) => (file, index.trim().parse().ok()?),
        None => (resource, 0),
    };
    let mut name = [0u16; 260];
    let file = to_wide(file.trim().trim_matches('"'));
    if file.len() > name.len() {
        return None;
    }
    name[..file.len()].copy_from_slice(&file);
    let mut icons = [HICON::default()];
    unsafe {
        let got = PrivateExtractIconsW(&name, index, 256, 256, Some(&mut icons), None, 0);
        if got == 0 || got == u32::MAX || icons[0].0.is_null() {
            return None;
        }
        let found = of_handle(icons[0], most);
        let _ = DestroyIcon(icons[0]);
        found
    }
}

/// The icon a window shows in its title bar.
pub(crate) fn of_window(window: HWND, most: u32) -> Option<Arc<Icon>> {
    unsafe {
        let mut answer = 0usize;
        SendMessageTimeoutW(
            window,
            WM_GETICON,
            WPARAM(ICON_BIG as usize),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            150,
            Some(&mut answer),
        );
        if answer == 0 {
            answer = GetClassLongPtrW(window, GCLP_HICON);
        }
        (answer != 0).then(|| of_handle(HICON(answer as *mut c_void), most))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinking_keeps_the_average_and_the_shape() {
        // Left half white, right half empty.
        let side = 64usize;
        let picture: Vec<u8> = (0..side * side).flat_map(|at| [if at % side < 32 { 255u8 } else { 0 }; 4]).collect();
        for to in [32u32, 28, 13] {
            let small = shrink(&picture, side as u32, to);
            assert_eq!(small.len(), (to * to * 4) as usize);
            assert_eq!((small[3], small[(to as usize - 1) * 4 + 3]), (255, 0));
            let sum: u32 = small.chunks_exact(4).map(|pixel| u32::from(pixel[3])).sum();
            let average = sum as f32 / (to * to) as f32;
            assert!((average - 127.5).abs() < 2.0, "{to}: {average}");
        }
        assert_eq!(shrink(&picture, 64, 64), picture);
    }

    #[test]
    fn a_small_icon_in_a_large_picture_is_cut_out() {
        let mut picture = vec![0u8; 256 * 256 * 4];
        for y in 104..152 {
            for x in 104..152 {
                picture[(y * 256 + x) * 4 + 3] = 255;
            }
        }
        let (side, pixels) = crop(256, picture.clone());
        assert_eq!(side, 48);
        assert!(pixels.chunks_exact(4).all(|pixel| pixel[3] == 255));
        // The frame around it is left out.
        for at in 0..256 {
            for (x, y) in [(at, 0), (at, 255), (0, at), (255, at)] {
                picture[(y * 256 + x) * 4 + 3] = 90;
            }
        }
        assert_eq!(crop(256, picture.clone()).0, 48);
        // A large one stays as it is.
        for (x, y) in [(20, 20), (235, 235)] {
            picture[(y * 256 + x) * 4 + 3] = 255;
        }
        assert_eq!(crop(256, picture).0, 256);
    }

    #[test]
    fn the_largest_logo_without_a_plate_wins() {
        let names = [
            "App.png",
            "App.scale-400.png",
            "App.targetsize-256.png",
            "App.targetsize-48_altform-unplated.png",
            "App.targetsize-256_altform-lightunplated.png",
            "App.targetsize-96_altform-unplated.png",
            "Apple.targetsize-256_altform-unplated.png",
        ];
        let names = names.map(String::from);
        assert_eq!(best_logo(&names, "App").unwrap(), "App.targetsize-96_altform-unplated.png");
        assert_eq!(best_logo(&names[..3], "App"), None);
    }

    #[test]
    fn colours_are_multiplied_only_once() {
        let mut plain = [200, 100, 50, 128];
        multiply(&mut plain);
        assert_eq!(plain, [100, 50, 25, 128]);
        multiply(&mut plain);
        assert_eq!(plain, [100, 50, 25, 128]);
    }
}
