//! How the bar itself is filled: clear, blurred, or in a colour. Windows has a function for that which
//! is in no documentation, but is there in every version of Windows 10. The taskbar of Windows 11
//! takes no notice of it.

use std::ffi::c_void;
use std::sync::OnceLock;
use windows::core::{s, w, BOOL};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_DWMCOMPOSITIONCHANGED};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Filling {
    /// As Windows wants it.
    Usual,
    Solid,
    Clear,
    Blur,
    /// Blurred more, with a little noise.
    Acrylic,
}

#[repr(C)]
struct Policy {
    state: i32,
    flags: i32,
    /// Alpha, blue, green, red.
    colour: u32,
    animation: i32,
}

#[repr(C)]
struct Attribute {
    what: i32,
    data: *mut c_void,
    size: usize,
}

const ACCENT_POLICY: i32 = 19;

type Set = unsafe extern "system" fn(HWND, *mut Attribute) -> BOOL;

fn function() -> Option<Set> {
    static FOUND: OnceLock<Option<Set>> = OnceLock::new();
    *FOUND.get_or_init(|| unsafe {
        let library = GetModuleHandleW(w!("user32.dll")).ok()?;
        let found = GetProcAddress(library, s!("SetWindowCompositionAttribute"))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, Set>(found))
    })
}

/// `alpha` is how strong the colour is, from 0 to 255.
pub(crate) fn fill(bar: HWND, filling: Filling, rgb: u32, alpha: u8) {
    if filling == Filling::Usual {
        // The bar then asks itself again what it should look like.
        unsafe { SendMessageTimeoutW(bar, WM_DWMCOMPOSITIONCHANGED, WPARAM(1), LPARAM(0), SMTO_ABORTIFHUNG, 300, None) };
        return;
    }
    let state = match filling {
        Filling::Usual => 0,
        Filling::Solid => 1,
        Filling::Clear => 2,
        Filling::Blur => 3,
        Filling::Acrylic => 4,
    };
    // Acrylic without any colour is drawn as if it was not there, and catches no clicks.
    let alpha = if filling == Filling::Acrylic { alpha.max(1) } else { alpha };
    let [_, r, g, b] = rgb.to_be_bytes();
    let mut policy = Policy { state, flags: 2, colour: u32::from_be_bytes([alpha, b, g, r]), animation: 0 };
    let mut attribute = Attribute { what: ACCENT_POLICY, data: (&raw mut policy).cast(), size: size_of::<Policy>() };
    if let Some(set) = function() {
        let _ = unsafe { set(bar, &mut attribute) };
    }
}
