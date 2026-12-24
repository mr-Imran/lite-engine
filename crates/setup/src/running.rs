//! Parts of the program that run while their files are to be exchanged.

use lite_desktop::talk::{self, Word};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_CLOSE};

/// How long everything has to end by itself.
const PATIENCE: Duration = Duration::from_secs(12);

struct Process(HANDLE);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn program(process: &Process) -> Option<PathBuf> {
    let mut name = vec![0; 1024];
    let mut size = name.len() as u32;
    unsafe { QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut size) }.ok()?;
    Some(PathBuf::from(String::from_utf16_lossy(&name[..size as usize])))
}

/// Whether a file is in a folder, for Windows, which does not care about capitals.
fn is_in(file: &Path, folder: &Path) -> bool {
    let small = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
    small(file).starts_with(small(folder))
}

/// Everything that was started from the folder, but not this program.
fn all(folder: &Path) -> Vec<Process> {
    let mut found = Vec::new();
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return found;
        };
        let list = Process(list);
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list.0, &mut entry);
        while more.is_ok() {
            if entry.th32ProcessID != std::process::id() {
                let rights = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE;
                if let Ok(process) = OpenProcess(rights, false, entry.th32ProcessID).map(Process) {
                    if program(&process).is_some_and(|file| is_in(&file, folder)) {
                        found.push(process);
                    }
                }
            }
            more = Process32NextW(list.0, &mut entry);
        }
    }
    found
}

fn wait(processes: &[Process], until: Instant) -> bool {
    processes.iter().all(|process| {
        let left = until.saturating_duration_since(Instant::now()).as_millis() as u32;
        unsafe { WaitForSingleObject(process.0, left) == WAIT_OBJECT_0 }
    })
}

/// Asks the service and the window to end, and waits for that. The service puts wallpaper and
/// taskbar back while it ends, so it is only ended by force if it does not answer at all.
pub fn end(folder: &Path) -> bool {
    let running = all(folder);
    if running.is_empty() {
        return true;
    }
    talk::say(Word::Quit);
    unsafe {
        if let Ok(window) = FindWindowW(windows::core::w!("LiteEngineWindow"), None) {
            let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    if !wait(&running, Instant::now() + PATIENCE) {
        for process in all(folder) {
            let _ = unsafe { TerminateProcess(process.0, 1) };
        }
    }
    // One may have started another one meanwhile, such as the guard of the taskbar.
    wait(&all(folder), Instant::now() + PATIENCE / 2) && all(folder).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capitals_do_not_matter_but_whole_names_do() {
        assert!(is_in(Path::new(r"C:\Apps\Lite Engine\engine\a.exe"), Path::new(r"c:\apps\lite engine")));
        assert!(!is_in(Path::new(r"C:\Apps\Lite Engine 2\a.exe"), Path::new(r"C:\Apps\Lite Engine")));
    }

    #[test]
    fn a_folder_without_programs_is_free() {
        assert!(end(Path::new(r"C:\there is nothing here")));
    }
}
