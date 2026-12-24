//! The window alone. With `quiet` it opens behind all others, for tests.

fn main() -> windows::core::Result<()> {
    let home = lite_core::home::Home::find().expect("a place for the files");
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        let per_monitor = windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2;
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(per_monitor);
    }
    lite_ui::run(home, None, std::env::args().any(|word| word == "quiet"), || println!("the service would be started"))
}
