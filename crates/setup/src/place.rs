//! What is on the computer when Lite Engine is installed, and how it gets there and away again.

use crate::bundle::File;
use crate::running;
use lite_core::home::Home;
use lite_desktop::sign_in;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use windows::core::{w, Interface, Result as Outcome, GUID, HSTRING, PCWSTR};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;

pub const PROGRAM: &str = "LiteEngine.exe";
/// Which files are ours. Everything else in the folder stays as it is.
const LIST: &str = "files.txt";
const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\LiteEngine";
const LINK: &str = "Lite Engine.lnk";
/// For tests: a folder that stands for the desktop and the start menu, and an entry nobody sees.
const TRY: &str = "LITE_ENGINE_SETUP_TRY";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub folder: PathBuf,
    pub with_windows: bool,
    pub on_desktop: bool,
}

fn tried() -> Option<PathBuf> {
    std::env::var_os(TRY).filter(|path| !path.is_empty()).map(PathBuf::from)
}

fn entry() -> HSTRING {
    HSTRING::from(if tried().is_some() { r"Software\LiteEngineTest\setup" } else { ENTRY })
}

fn known(folder: &GUID) -> Option<PathBuf> {
    unsafe {
        let name = SHGetKnownFolderPath(folder, KF_FLAG_DEFAULT, None).ok()?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.0.cast()));
        path
    }
}

fn links() -> [Option<PathBuf>; 2] {
    match tried() {
        Some(folder) => ["menu", "desktop"].map(|name| Some(folder.join(name).join(LINK))),
        None => [&FOLDERID_Programs, &FOLDERID_Desktop].map(|folder| known(folder).map(|folder| folder.join(LINK))),
    }
}

/// Where it is installed.
pub fn installed() -> Option<PathBuf> {
    let mut name = vec![0u16; 1024];
    let mut size = name.len() as u32 * 2;
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, &entry(), w!("InstallLocation"), RRF_RT_REG_SZ, None, Some(name.as_mut_ptr().cast()), Some(&mut size)).ok().ok()?;
    }
    let folder = PathBuf::from(String::from_utf16_lossy(&name[..(size as usize / 2).saturating_sub(1)]));
    folder.join(PROGRAM).is_file().then_some(folder)
}

/// What is offered in the setup.
pub fn proposal() -> Choice {
    if let Some(folder) = installed() {
        let on_desktop = links()[1].as_ref().is_some_and(|link| link.exists());
        return Choice { folder, with_windows: sign_in::starts(), on_desktop };
    }
    let programs = known(&FOLDERID_UserProgramFiles).or_else(|| known(&FOLDERID_LocalAppData)).unwrap_or_default();
    Choice { folder: programs.join("Lite Engine"), with_windows: true, on_desktop: true }
}

/// A folder that has other things in it already gets one for us inside of it.
pub fn folder_in(chosen: &Path) -> PathBuf {
    let empty = fs::read_dir(chosen).map_or(true, |mut inside| inside.next().is_none());
    let ours = chosen.join(LIST).is_file();
    if chosen.parent().is_some() && (empty || ours) { chosen.to_owned() } else { chosen.join("Lite Engine") }
}

fn with(file: &Path, end: &str) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(end);
    PathBuf::from(name)
}

fn listed(folder: &Path) -> Vec<PathBuf> {
    let list = fs::read_to_string(folder.join(LIST)).unwrap_or_default();
    // It could have been changed by hand: nothing may lead out of the folder.
    let inside = |name: &PathBuf| name.components().all(|part| matches!(part, std::path::Component::Normal(_)));
    list.lines().filter(|line| !line.is_empty()).map(PathBuf::from).filter(inside).collect()
}

/// Removes files of ours and folders that are empty then.
fn clear<'a>(folder: &Path, names: impl Iterator<Item = &'a PathBuf>) -> io::Result<()> {
    let mut problem = Ok(());
    for name in names {
        match fs::remove_file(folder.join(name)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => problem = Err(error),
            _ => {}
        }
        for above in name.ancestors().skip(1).take_while(|above| !above.as_os_str().is_empty()) {
            // Fails if there is still something in it, and that is right.
            let _ = fs::remove_dir(folder.join(above));
        }
    }
    problem
}

/// Puts the files into the folder. Either all of them are new afterwards, or none.
fn exchange(folder: &Path, files: &[File], mut progress: impl FnMut(f32)) -> io::Result<()> {
    let before = listed(folder);
    let list: String = files.iter().map(|file| file.name.to_string_lossy().replace('\\', "/") + "\n").collect::<String>() + LIST + "\n";
    let list = File { name: LIST.into(), data: list.into_bytes() };
    let all: Vec<&File> = files.iter().chain([&list]).collect();
    let size = all.iter().map(|file| file.data.len()).sum::<usize>().max(1);
    let (new, old) = (|file: &File| with(&folder.join(&file.name), ".new"), |file: &File| with(&folder.join(&file.name), ".old"));

    let mut done = 0;
    let written = all.iter().try_for_each(|file| {
        let to = new(file);
        fs::create_dir_all(to.parent().unwrap_or(folder))?;
        fs::write(&to, &file.data)?;
        done += file.data.len();
        progress(done as f32 / size as f32);
        Ok(())
    });
    let mut moved = Vec::new();
    let exchanged = written.and_then(|()| {
        all.iter().try_for_each(|file| {
            let place = folder.join(&file.name);
            let _ = fs::remove_file(old(file));
            let had = place.exists();
            if had {
                fs::rename(&place, old(file))?;
            }
            moved.push((*file, had));
            fs::rename(new(file), &place)
        })
    });
    if let Err(error) = exchanged {
        for (file, had) in moved.into_iter().rev() {
            let place = folder.join(&file.name);
            let _ = fs::remove_file(&place);
            if had {
                let _ = fs::rename(old(file), &place);
            }
        }
        let _ = clear(folder, all.iter().map(|file| with(&file.name, ".new")).collect::<Vec<_>>().iter());
        return Err(error);
    }
    for file in &all {
        let _ = fs::remove_file(old(file));
    }
    let gone = before.iter().filter(|name| !all.iter().any(|file| file.name == **name));
    let _ = clear(folder, gone);
    Ok(())
}

fn link(at: &Path, folder: &Path) -> Outcome<()> {
    fs::create_dir_all(at.parent().unwrap_or(at))?;
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(folder.join(PROGRAM).as_path()))?;
        link.SetWorkingDirectory(&HSTRING::from(folder))?;
        link.SetDescription(w!("Live wallpapers, a dock and widgets"))?;
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(at), true)
    }
}

fn note(folder: &Path, size: usize) -> Outcome<()> {
    let program = folder.join(PROGRAM);
    let texts = [
        ("DisplayName", "Lite Engine".to_owned()),
        ("DisplayVersion", env!("CARGO_PKG_VERSION").to_owned()),
        ("Publisher", "Imran".to_owned()),
        ("URLInfoAbout", "https://imrann.my.id".to_owned()),
        ("HelpLink", concat!(env!("CARGO_PKG_REPOSITORY"), "/issues").to_owned()),
        ("InstallLocation", folder.display().to_string()),
        ("DisplayIcon", program.display().to_string()),
        ("UninstallString", format!("\"{}\" --remove", program.display())),
    ];
    let set = |name: &str, kind: REG_VALUE_TYPE, data: &[u8]| unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, &entry(), &HSTRING::from(name), kind.0, Some(data.as_ptr().cast()), data.len() as u32).ok()
    };
    for (name, text) in texts {
        let letters: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        set(name, REG_SZ, &letters)?;
    }
    for (name, number) in [("NoModify", 1), ("NoRepair", 1), ("EstimatedSize", size as u32 / 1024)] {
        set(name, REG_DWORD, &number.to_le_bytes())?;
    }
    Ok(())
}

/// Installs it, or replaces another version. `progress` goes from 0 to 1.
pub fn install(files: &[File], choice: &Choice, progress: impl FnMut(f32)) -> Result<(), String> {
    let folder = &choice.folder;
    if !folder.is_absolute() || folder.parent().is_none() {
        return Err("This is not a folder for a program.".into());
    }
    if !running::end(folder) {
        return Err("Lite Engine still runs and could not be ended. Please end it and try again.".into());
    }
    exchange(folder, files, progress).map_err(|error| format!("The files could not be written, and everything is as it was before. {error}"))?;
    let words = |error: windows::core::Error| format!("Windows could not note the program. {}", error.message());
    note(folder, files.iter().map(|file| file.data.len()).sum()).map_err(words)?;
    let [menu, desktop] = links();
    for (at, wanted) in [(menu, true), (desktop, choice.on_desktop)] {
        let Some(at) = at else {
            continue;
        };
        // A link is nice to have, but nothing depends on it.
        if wanted {
            let _ = link(&at, folder);
        } else {
            let _ = fs::remove_file(at);
        }
    }
    if tried().is_none() {
        let command = format!("\"{}\" --background", folder.join(PROGRAM).display());
        let _ = sign_in::set(choice.with_windows.then_some(command.as_str()));
    }
    Ok(())
}

/// Takes everything away again, and what the user has set only if wanted.
pub fn uninstall(folder: &Path, home: Option<&Home>) -> Result<(), String> {
    if !running::end(folder) {
        return Err("Lite Engine still runs and could not be ended. Please end it and try again.".into());
    }
    let names = listed(folder);
    if names.is_empty() {
        return Err("This folder does not have a list of its files, so nothing was removed.".into());
    }
    clear(folder, names.iter()).map_err(|error| format!("Some files are still in use. {error}"))?;
    let _ = fs::remove_dir(folder);
    if tried().is_none() {
        let _ = sign_in::set(None);
    }
    for at in links().into_iter().flatten() {
        let _ = fs::remove_file(at);
    }
    let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(entry().as_ptr())) };
    if let Some(home) = home {
        // Only what is ours: somebody may have chosen a folder for it that has more in it.
        for file in [home.settings(), home.library(), home.memory(), home.folder().join("updates.json")] {
            let _ = fs::remove_file(file);
        }
        for inside in ["Engine", "updates"] {
            let _ = fs::remove_dir_all(home.folder().join(inside));
        }
        let _ = fs::remove_dir(home.folder());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, data: &str) -> File {
        File { name: name.into(), data: data.into() }
    }

    fn read(folder: &Path, name: &str) -> Option<String> {
        fs::read_to_string(folder.join(name)).ok()
    }

    #[test]
    fn files_are_exchanged_as_a_whole() {
        let folder = std::env::temp_dir().join(format!("lite-setup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        exchange(&folder, &[file("a.exe", "1"), file("engine/b.dll", "1"), file("old/c.dll", "1")], |_| {}).unwrap();
        fs::write(folder.join("mine.txt"), "the user's").unwrap();
        let mut last = 0.0;
        exchange(&folder, &[file("a.exe", "2"), file("engine/b.dll", "2")], |now| last = now).unwrap();
        assert_eq!((read(&folder, "a.exe"), read(&folder, "engine/b.dll")), (Some("2".into()), Some("2".into())));
        // What is not needed any more is gone, with its folder.
        assert!(last == 1.0 && !folder.join("old").exists());

        // One file cannot be exchanged: all stay as they were.
        let held = fs::OpenOptions::new().read(true).open(folder.join("engine/b.dll")).unwrap();
        use std::os::windows::fs::OpenOptionsExt;
        let locked = fs::OpenOptions::new().read(true).share_mode(1).open(folder.join("engine/b.dll")).unwrap();
        assert!(exchange(&folder, &[file("a.exe", "3"), file("engine/b.dll", "3")], |_| {}).is_err());
        drop((held, locked));
        assert_eq!((read(&folder, "a.exe"), read(&folder, "engine/b.dll")), (Some("2".into()), Some("2".into())));
        let mut names: Vec<String> = fs::read_dir(&folder).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!(names, ["a.exe", "engine", "files.txt", "mine.txt"]);

        assert_eq!(folder_in(&folder), folder);
        clear(&folder, listed(&folder).iter()).unwrap();
        assert_eq!(read(&folder, "mine.txt").as_deref(), Some("the user's"));
        assert!(!folder.join("engine").exists());
        // Now it is a folder of somebody else.
        assert_eq!(folder_in(&folder), folder.join("Lite Engine"));
        assert_eq!(folder_in(Path::new(r"C:\")), Path::new(r"C:\Lite Engine"));
        fs::remove_dir_all(&folder).unwrap();
    }
}
