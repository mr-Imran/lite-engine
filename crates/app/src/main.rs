//! Lite Engine is one program with three faces: without words it opens the window, with `--background`
//! it is the service that shows the wallpaper, and with `--load` the panel that opens from the taskbar.
//! They are separate processes, so the window and the panel cost nothing while they are closed.

#![windows_subsystem = "windows"]

use lite_bar::dock::GUARD;
use lite_core::home::Home;
use lite_ui::Page;
use std::os::windows::process::CommandExt;
use std::process::{Command, ExitCode};
use windows::core::{w, HSTRING};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::{CREATE_BREAKAWAY_FROM_JOB, DETACHED_PROCESS};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};

const BACKGROUND: &str = "--background";
/// Removes the program: the first word is for the list of programs of Windows, the second for the
/// copy that does it, with the folder.
const REMOVE: &str = "--remove";
const REMOVE_FROM: &str = "--remove-from";

/// Starts this program again with `words`, on its own.
fn start(words: &[&str]) {
    let Ok(own) = std::env::current_exe() else {
        return;
    };
    // A program that starts us may want to take all of its children with it when it ends. Not every
    // one lets them go, and then it has to be without that.
    for flags in [DETACHED_PROCESS | CREATE_BREAKAWAY_FROM_JOB, DETACHED_PROCESS] {
        if Command::new(&own).args(words).creation_flags(flags.0).spawn().is_ok() {
            return;
        }
    }
}

/// A program cannot remove itself while it runs, so a copy does it. The copy goes away with the other
/// temporary files.
fn remove_by_copy(quiet: bool) -> std::io::Result<()> {
    let own = std::env::current_exe()?;
    let folder = std::env::temp_dir().join(format!("LiteEngine-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let copy = folder.join("Remove Lite Engine.exe");
    std::fs::copy(&own, &copy)?;
    let mut command = Command::new(copy);
    command.arg(REMOVE_FROM).arg(own.parent().unwrap_or(&own)).current_dir(folder);
    if quiet {
        command.arg("--quiet");
    }
    command.spawn().map(|_| ())
}

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let has = |word: &str| words.iter().any(|known| known == word);
    let Some(home) = Home::find() else {
        return ExitCode::FAILURE;
    };
    // Waits for the service to end and puts the taskbar back if the service could not.
    if let [guard, process] = words.as_slice() {
        if guard == GUARD {
            process.parse().map(lite_bar::dock::guard).unwrap_or_default();
            return ExitCode::SUCCESS;
        }
    }
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    if let [load, keeper] = words.as_slice() {
        if load == lite_monitor::LOAD {
            let shown = keeper.parse().is_ok_and(|keeper| lite_monitor::show(keeper, start).is_ok());
            return if shown { ExitCode::SUCCESS } else { ExitCode::FAILURE };
        }
    }
    if has(REMOVE) {
        return remove_by_copy(has("--quiet")).map_or(ExitCode::FAILURE, |()| ExitCode::SUCCESS);
    }
    if let Some(folder) = words.iter().position(|word| word == REMOVE_FROM).and_then(|at| words.get(at + 1)) {
        return lite_setup::remove(folder.into(), has("--quiet")).map_or(ExitCode::FAILURE, |()| ExitCode::SUCCESS);
    }
    let done = if has(BACKGROUND) {
        lite_service::run(home, start)
    } else {
        lite_ui::run(home, has("--taskbar").then_some(Page::Taskbar), has("--quiet"), || start(&[BACKGROUND]))
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            if !has(BACKGROUND) {
                let text = HSTRING::from(format!("Lite Engine cannot open its window.\n\n{}", error.message()));
                unsafe { MessageBoxW(None, &text, w!("Lite Engine"), MB_ICONERROR) };
            }
            ExitCode::FAILURE
        }
    }
}
