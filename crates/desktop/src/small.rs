//! Small pictures of files, and the wallpaper of Windows itself.

use std::path::{Path, PathBuf};
use windows::core::{Result, HSTRING};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_THUMBNAILONLY};
use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};

pub struct Still {
    pub size: (u32, u32),
    /// BGRA with the colours already multiplied.
    pub pixels: Vec<u8>,
}

/// What Windows shows on the desktop if nobody else does.
pub fn of_windows() -> Option<PathBuf> {
    let mut name = [0u16; 1024];
    unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, name.len() as u32, Some(name.as_mut_ptr().cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) }.ok()?;
    let long = name.iter().position(|letter| *letter == 0)?;
    let file = PathBuf::from(String::from_utf16(&name[..long]).ok()?);
    file.is_file().then_some(file)
}

/// The picture of a file as the Explorer shows it. Windows makes it and keeps it.
pub fn still(file: &Path, wide: u32) -> Result<Still> {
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
