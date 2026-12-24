//! Rounded taskbar shapes for Windows 10. Its glass always fills the whole bar, whatever region the
//! window has. So the bar itself becomes see-through, and the shape is a window right behind it.

use crate::bars::Taskbar;
use crate::options::Buttons;
use std::collections::HashMap;
use std::sync::Once;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BLENDFUNCTION, DIB_RGB_COLORS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindow, RegisterClassExW, SetWindowPos, UpdateLayeredWindow,
    GW_HWNDNEXT, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSENDCHANGING, SWP_NOSIZE, SWP_SHOWWINDOW, ULW_ALPHA, WNDCLASSEXW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

/// What a shape looks like. Lengths are pixels, measured from the left top corner of the bar.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Look {
    pub(crate) size: (i32, i32),
    pub(crate) parts: Vec<(i32, i32)>,
    pub(crate) margin_y: i32,
    pub(crate) radius: i32,
    pub(crate) rgb: u32,
    pub(crate) alpha: u8,
    /// Strength of the thin line around it.
    pub(crate) rim: u8,
    pub(crate) light: bool,
}

/// The stretches of a bar that get a shape of their own: Start and search, the programs, the clock.
/// Neighbours that nearly touch become one. `group` is where Start and the programs stand together.
pub(crate) fn islands(
    left: i32,
    right: i32,
    bar_left: i32,
    buttons: &Buttons,
    group: Option<(i32, i32)>,
) -> Vec<(i32, i32)> {
    const AIR: i32 = 8;
    let at = |x: i32| (x - bar_left).clamp(left, right);
    let mut parts: Vec<(i32, i32)> = Vec::new();
    let clock = (at(buttons.strip.right), right);
    let ranges = match group {
        Some((from, to)) => vec![((from - AIR).max(left), (to + AIR).min(right)), clock],
        None => vec![(left, at(buttons.strip.left)), (at(buttons.first - AIR), at(buttons.last + AIR)), clock],
    };
    for (from, to) in ranges {
        match parts.last_mut() {
            Some(before) if from - before.1 < 2 * AIR => before.1 = before.1.max(to),
            _ if to - from >= 2 * AIR => parts.push((from, to)),
            _ => {}
        }
    }
    parts
}

/// How much of a pixel lies inside a rounded box, from its distance to the edge.
fn inside(x: f32, y: f32, area: (f32, f32, f32, f32), radius: f32) -> f32 {
    let (left, top, right, bottom) = area;
    let (half_w, half_h) = ((right - left) / 2.0, (bottom - top) / 2.0);
    let radius = radius.min(half_w).min(half_h);
    let across = (x - (left + right) / 2.0).abs() - half_w + radius;
    let down = (y - (top + bottom) / 2.0).abs() - half_h + radius;
    let distance = across.max(0.0).hypot(down.max(0.0)) + across.max(down).min(0.0) - radius;
    0.5 - distance
}

/// The picture: BGRA with the colours already multiplied by their alpha.
fn paint(look: &Look) -> Vec<u32> {
    let (wide, high) = look.size;
    let mut pixels = vec![0u32; (wide * high) as usize];
    let fill = [16, 8, 0].map(|shift| ((look.rgb >> shift) & 0xFF) as f32);
    let line = if look.light { 0.0 } else { 255.0 };
    let (alpha, rim) = (f32::from(look.alpha) / 255.0, f32::from(look.rim) / 255.0);
    for &(from, to) in &look.parts {
        let area = (from as f32, look.margin_y as f32, to as f32, (high - look.margin_y) as f32);
        for y in look.margin_y.max(0)..(high - look.margin_y).min(high) {
            for x in from.max(0)..to.min(wide) {
                let depth = inside(x as f32 + 0.5, y as f32 + 0.5, area, look.radius as f32);
                let cover = depth.clamp(0.0, 1.0);
                if cover <= 0.0 {
                    continue;
                }
                let edge = rim * (1.0 - (depth - 1.0).clamp(0.0, 1.0));
                let whole = (edge + alpha * (1.0 - edge)) * cover;
                let part = |channel: f32| ((line * edge + channel * alpha * (1.0 - edge)) * cover).round() as u32;
                pixels[(y * wide + x) as usize] =
                    ((whole * 255.0).round() as u32) << 24 | part(fill[0]) << 16 | part(fill[1]) << 8 | part(fill[2]);
            }
        }
    }
    pixels
}

struct Shape {
    window: HWND,
    look: Look,
    place: RECT,
}

impl Drop for Shape {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.window);
        }
    }
}

/// The shapes that are up now, by taskbar.
#[derive(Default)]
pub(crate) struct Shapes {
    shown: HashMap<isize, Shape>,
}

impl Shapes {
    /// Puts the shape behind the bar; `false` if Windows did not let it.
    pub(crate) fn show(&mut self, bar: &Taskbar, look: Look) -> bool {
        let key = bar.window.0 as isize;
        let same = self.shown.get(&key).is_some_and(|shape| shape.look == look && shape.place == bar.rect);
        if !same {
            let known = self.shown.get(&key).map(|shape| shape.window);
            let Some(window) = known.or_else(create) else {
                return false;
            };
            if !present(window, &bar.rect, &look) {
                match self.shown.remove(&key) {
                    Some(shape) => drop(shape),
                    None => unsafe {
                        let _ = DestroyWindow(window);
                    },
                }
                return false;
            }
            if let Some(shape) = self.shown.get_mut(&key) {
                (shape.look, shape.place) = (look, bar.rect);
            } else {
                self.shown.insert(key, Shape { window, look, place: bar.rect });
            }
        }
        let window = self.shown[&key].window;
        unsafe {
            if !same || GetWindow(bar.window, GW_HWNDNEXT).ok() != Some(window) {
                let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOSENDCHANGING | SWP_SHOWWINDOW;
                let _ = SetWindowPos(window, Some(bar.window), 0, 0, 0, 0, flags);
            }
        }
        true
    }

    /// Takes the shape away; `true` if there was one.
    pub(crate) fn hide(&mut self, bar: isize) -> bool {
        self.shown.remove(&bar).is_some()
    }

    pub(crate) fn hide_all(&mut self) {
        self.shown.clear();
    }

    pub(crate) fn keep(&mut self, bars: &[Taskbar]) {
        self.shown.retain(|key, _| bars.iter().any(|bar| bar.window.0 as isize == *key));
    }
}

extern "system" fn window_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(window, message, w, l) }
}

fn create() -> Option<HWND> {
    static CLASS: Once = Once::new();
    let class = w!("LiteEngineShape");
    unsafe {
        let module = GetModuleHandleW(None).ok()?;
        CLASS.call_once(|| {
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(window_proc),
                hInstance: module.into(),
                lpszClassName: class,
                ..Default::default()
            });
        });
        let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        CreateWindowExW(style, class, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(module.into()), None).ok()
    }
}

fn present(window: HWND, place: &RECT, look: &Look) -> bool {
    let (wide, high) = look.size;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: wide,
            biHeight: -high,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        let dc = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return false;
        };
        let pixels = paint(look);
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u32>(), pixels.len());
        let before = SelectObject(dc, bitmap.into());
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        };
        let done = UpdateLayeredWindow(
            window,
            None,
            Some(&POINT { x: place.left, y: place.top }),
            Some(&SIZE { cx: wide, cy: high }),
            Some(dc),
            Some(&POINT::default()),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        SelectObject(dc, before);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        done.is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buttons(first: i32, last: i32) -> Buttons {
        let strip = RECT { left: 2064, right: 3776, top: 0, bottom: 40 };
        Buttons { list: HWND::default(), strip, list_left: 2064, first, last, count: 5 }
    }

    #[test]
    fn the_bar_falls_apart_into_islands() {
        // Programs next to the search box: two islands. In the middle: three. Up to the clock: one.
        assert_eq!(islands(6, 1918, 1920, &buttons(2067, 3000), None), [(6, 1088), (1856, 1918)]);
        assert_eq!(islands(6, 1918, 1920, &buttons(2400, 3300), None), [(6, 144), (472, 1388), (1856, 1918)]);
        assert_eq!(islands(6, 1918, 1920, &buttons(2067, 3770), None), [(6, 1918)]);
        // A dock and the clock; close to the clock it is one piece.
        assert_eq!(islands(6, 1918, 1920, &buttons(2400, 3300), Some((336, 1380))), [(328, 1388), (1856, 1918)]);
        assert_eq!(islands(6, 1918, 1920, &buttons(2400, 3300), Some((0, 1850))), [(6, 1918)]);
    }

    #[test]
    fn a_shape_is_round_at_the_ends_and_empty_around() {
        let look = Look {
            size: (200, 40),
            parts: vec![(10, 190)],
            margin_y: 4,
            radius: 16,
            rgb: 0x204060,
            alpha: 128,
            rim: 0,
            light: false,
        };
        let pixels = paint(&look);
        let at = |x: usize, y: usize| pixels[y * 200 + x];
        for (x, y) in [(5, 20), (100, 2), (100, 37), (10, 4), (189, 35), (195, 20)] {
            assert_eq!(at(x, y), 0, "{x},{y}");
        }
        assert_eq!(at(100, 20), 0x8010_2030, "multiplied by its alpha");
        assert_eq!(at(11, 20) >> 24, 128);
        for pixel in &pixels {
            assert!((0..3).all(|part| (pixel >> (part * 8)) & 0xFF <= pixel >> 24));
        }
        // The rim is only a line.
        let pixels = paint(&Look { rim: 200, ..look });
        assert!(pixels[4 * 200 + 100] >> 24 > 200 && pixels[20 * 200 + 100] >> 24 == 128);
    }
}
