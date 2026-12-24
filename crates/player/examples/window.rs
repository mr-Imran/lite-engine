//! Plays a video without sound in a window behind all others, for measurements.
//! window <file> <x> <y> <width> <height> <seconds> [sound] [resize] [hold] [restless]
//! The sound plays at volume 0. With "restless", size, fit and colours change all the time.

use lite_core::settings::{Fit, Picture, Playback};
use lite_player::{Player, Target};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(window, message, w, l) }
}

fn main() -> windows::core::Result<()> {
    let words: Vec<String> = std::env::args().collect();
    let number = |index: usize| words[index].parse::<i32>().expect("a number");
    let (x, y, wide, high) = (number(2), number(3), number(4), number(5));
    let window = unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: GetModuleHandleW(None)?.into(),
            lpszClassName: w!("LiteEngineExample"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let look = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP;
        CreateWindowExW(look, class.lpszClassName, w!("Lite Engine"), WS_POPUP, x, y, wide, high, None, None, None, None)?
    };
    let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
    unsafe { SetWindowPos(window, Some(HWND_BOTTOM), 0, 0, 0, 0, how) }?;
    let target = Target { window: window.0 as isize, size: (wide as u32, high as u32), fit: Fit::Fill, within: None };
    let player = Player::start(words[1].clone().into(), vec![target], Playback::default(), Duration::from_millis(400), None)?;
    let wants = |what: &str| words.iter().skip(7).any(|word| word == what);
    if wants("sound") {
        player.set_playback(&Playback { muted: false, volume: 0, ..Playback::default() });
        player.set_sound(true);
    }
    let half = Instant::now() + Duration::from_secs(number(6) as u64) / 2;
    let mut halved = false;
    let end = Instant::now() + Duration::from_secs(number(6) as u64);
    let mut turn = 0;
    while Instant::now() < end {
        let mut message = MSG::default();
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe { DispatchMessageW(&message) };
        }
        if Instant::now() > half && !std::mem::replace(&mut halved, true) {
            println!("{:?}", player.state());
            if wants("resize") {
                unsafe { SetWindowPos(window, None, 0, 0, wide / 2, high / 2, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE) }?;
                player.set_targets(&[Target { size: (wide as u32 / 2, high as u32 / 2), ..target }]);
            }
            if wants("hold") {
                player.run(&[lite_core::rules::Run::Hold]);
            }
        }
        if wants("restless") {
            turn += 1;
            let size = (200 + turn * 337 % 1700, 150 + turn * 211 % 900);
            let fit = [Fit::Fill, Fit::Middle, Fit::Stretch, Fit::Whole][turn as usize % 4];
            player.set_targets(&[Target { size, fit, ..target }]);
            if turn % 3 == 0 {
                let picture = Picture { saturation: (turn * 17 % 200) as u16, ..Picture::default() };
                player.set_playback(&Playback { picture, ..Playback::default() });
            }
            std::thread::sleep(Duration::from_millis(u64::from(3 + turn * 7 % 40)));
        } else {
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    println!("{:?}", player.state());
    Ok(())
}
