//! A picture in memory that Direct2D can paint on and that a see-through window can show.

use std::cell::RefCell;
use std::ffi::c_void;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::{DWriteCreateFactory, IDWriteFactory, DWRITE_FACTORY_TYPE_SHARED};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;

pub struct Surface {
    pub dc: HDC,
    picture: HBITMAP,
    before: HGDIOBJ,
    pixels: *mut u32,
    count: usize,
}

impl Surface {
    pub fn new(wide: i32, high: i32) -> Option<Self> {
        let kind = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: wide.max(1),
                // The first row is the top one.
                biHeight: -high.max(1),
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels: *mut c_void = std::ptr::null_mut();
        unsafe {
            let dc = CreateCompatibleDC(None);
            let Ok(picture) = CreateDIBSection(None, &kind, DIB_RGB_COLORS, &mut pixels, None, 0) else {
                let _ = DeleteDC(dc);
                return None;
            };
            let count = wide.max(1) as usize * high.max(1) as usize;
            Some(Self { dc, picture, before: SelectObject(dc, picture.into()), pixels: pixels.cast(), count })
        }
    }
}

impl Surface {
    /// Row by row from the top, with the colours already multiplied.
    pub fn pixels(&mut self) -> &mut [u32] {
        // What was drawn before has to be there.
        let _ = unsafe { GdiFlush() };
        unsafe { std::slice::from_raw_parts_mut(self.pixels, self.count) }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.before);
            let _ = DeleteObject(self.picture.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// What is needed to paint on a [`Surface`].
#[derive(Clone)]
pub(crate) struct Tools {
    pub(crate) target: ID2D1DCRenderTarget,
    pub(crate) brush: ID2D1SolidColorBrush,
    pub(crate) write: IDWriteFactory,
}

thread_local! {
    static TOOLS: RefCell<Option<Tools>> = const { RefCell::new(None) };
}

/// The tools of this thread; they are made when they are needed for the first time.
pub(crate) fn tools() -> Option<Tools> {
    TOOLS.with_borrow_mut(|tools| {
        if tools.is_none() {
            *tools = make().ok();
        }
        tools.clone()
    })
}

/// After an error they have to be made again.
pub(crate) fn forget_tools() {
    TOOLS.set(None);
}

fn make() -> windows::core::Result<Tools> {
    let about = D2D1_RENDER_TARGET_PROPERTIES {
        // A dock is small. The processor paints it faster than it could be fetched from the graphics chip.
        r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0,
        dpiY: 96.0,
        ..Default::default()
    };
    unsafe {
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let target = factory.CreateDCRenderTarget(&about)?;
        let brush = target.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
        Ok(Tools { target, brush, write: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? })
    }
}
