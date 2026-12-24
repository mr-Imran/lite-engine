//! The graphics chip a window is shown by.

use crate::brush::Brush;
use windows::core::{Interface, Result};
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter, IDXGIDevice1, IDXGIFactory1};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
use windows::Win32::Media::MediaFoundation::{IMFDXGIDeviceManager, MFCreateDXGIDeviceManager};

pub(crate) struct Gpu {
    pub(crate) device: ID3D11Device,
    pub(crate) dxgi: IDXGIDevice1,
    pub(crate) context: ID3D11DeviceContext,
    pub(crate) lock: ID3D11Multithread,
    pub(crate) brush: Brush,
    /// Lets the decoder work on the same device.
    pub(crate) shared: IMFDXGIDeviceManager,
}

/// In a computer with two graphics chips, pictures made on the wrong one have to be copied over for
/// every refresh of the screen.
fn chip_of(window: HWND) -> Result<Option<IDXGIAdapter>> {
    unsafe {
        let screen = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        for chip in (0..).map_while(|index| factory.EnumAdapters(index).ok()) {
            let mut outputs = (0..).map_while(|index| chip.EnumOutputs(index).ok());
            if outputs.any(|output| output.GetDesc().is_ok_and(|about| about.Monitor == screen)) {
                return Ok(Some(chip));
            }
        }
        Ok(None)
    }
}

impl Gpu {
    /// Lets the chip begin with what it was told so far.
    pub(crate) fn begin(&self) {
        unsafe { self.context.Flush() };
    }

    pub(crate) fn of(window: HWND) -> Result<Self> {
        let chip = chip_of(window)?;
        let kind = if chip.is_some() { D3D_DRIVER_TYPE_UNKNOWN } else { D3D_DRIVER_TYPE_HARDWARE };
        // Some drivers start a thread for every core, which only costs time with so little to do.
        let how = D3D11_CREATE_DEVICE_BGRA_SUPPORT
            | D3D11_CREATE_DEVICE_VIDEO_SUPPORT
            | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS;
        unsafe {
            let mut device = None;
            let none = HMODULE::default();
            D3D11CreateDevice(chip.as_ref(), kind, none, how, None, D3D11_SDK_VERSION, Some(&mut device), None, None)?;
            let device = device.expect("a device, as there was no error");
            // The decoder uses it from threads of its own.
            let lock: ID3D11Multithread = device.cast()?;
            let _ = lock.SetMultithreadProtected(true);
            let (mut token, mut shared) = (0, None);
            MFCreateDXGIDeviceManager(&mut token, &mut shared)?;
            let shared = shared.expect("a manager, as there was no error");
            shared.ResetDevice(&device, token)?;
            let dxgi: IDXGIDevice1 = device.cast()?;
            dxgi.SetMaximumFrameLatency(1)?;
            Ok(Self { brush: Brush::new(&device)?, context: device.GetImmediateContext()?, lock, dxgi, shared, device })
        }
    }
}
