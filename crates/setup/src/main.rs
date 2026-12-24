//! `LiteEngine-…-Setup.exe`: without words it asks, `--update` is used by the program itself, and
//! `--quiet` installs without a window. `--to <folder>` chooses the folder.

#![windows_subsystem = "windows"]

use lite_setup::{setup, Way};
use std::process::ExitCode;
use windows::core::{w, HSTRING};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};

static BUNDLE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/bundle"));

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let has = |word: &str| words.iter().any(|known| known == word);
    let to = words.iter().position(|word| word == "--to").and_then(|at| words.get(at + 1)).map(Into::into);
    let way = if has("--quiet") {
        Way::Quiet
    } else if has("--update") {
        Way::Update
    } else {
        Way::Ask
    };
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    match setup(BUNDLE, way, to, has("--behind")) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            if way != Way::Quiet {
                unsafe { MessageBoxW(None, &HSTRING::from(why), w!("Lite Engine Setup"), MB_ICONERROR) };
            }
            ExitCode::FAILURE
        }
    }
}
