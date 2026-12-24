//! Finds Steam libraries, for Wallpaper Engine's shared assets and subscribed wallpapers.

use crate::project::PROJECT_FILE;
use std::path::{Path, PathBuf};
use windows::core::HSTRING;
use windows::Win32::System::Registry::{
    RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ,
};

fn registry_path(root: HKEY, key: &str, value: &str) -> Option<PathBuf> {
    let (key, value) = (HSTRING::from(key), HSTRING::from(value));
    let mut text = [0u16; 512];
    let mut bytes = std::mem::size_of_val(&text) as u32;
    unsafe {
        RegGetValueW(
            root,
            &key,
            &value,
            RRF_RT_REG_SZ,
            None,
            Some(text.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    }
    .ok()
    .ok()?;
    let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    let path = String::from_utf16_lossy(&text[..end]).replace('/', "\\");
    (!path.is_empty()).then(|| PathBuf::from(path))
}

/// Library folders named by Steam's `libraryfolders.vdf`.
fn listed_libraries(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|line| {
            let mut parts = line.split('"').filter(|part| !part.trim().is_empty());
            (parts.next()? == "path").then(|| parts.next())?
        })
        .map(|path| PathBuf::from(path.replace("\\\\", "\\")))
        .collect()
}

/// Every Steam library on this computer, the main one first.
pub fn libraries() -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    let mut add = |path: PathBuf| {
        let known = found.iter().any(|known| {
            known.as_os_str().to_string_lossy().to_lowercase()
                == path.as_os_str().to_string_lossy().to_lowercase()
        });
        if !known && path.join("steamapps").is_dir() {
            found.push(path);
        }
    };
    let roots = [
        registry_path(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath"),
        registry_path(
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Valve\Steam",
            "InstallPath",
        ),
    ];
    for root in roots.into_iter().flatten() {
        let vdf = std::fs::read_to_string(root.join(r"steamapps\libraryfolders.vdf"));
        add(root);
        for library in listed_libraries(&vdf.unwrap_or_default()) {
            add(library);
        }
    }
    found
}

/// Folders that hold Wallpaper Engine's subscribed wallpapers, one subfolder per item.
fn workshop_folders() -> Vec<PathBuf> {
    libraries()
        .into_iter()
        .flat_map(|library| {
            [
                library.join(r"steamapps\workshop\content").join(APP),
                // Wallpapers made or imported in Wallpaper Engine itself.
                library.join(r"steamapps\common\wallpaper_engine\projects\myprojects"),
            ]
        })
        .filter(|folder: &PathBuf| Path::is_dir(folder))
        .collect()
}

/// What Wallpaper Engine is called at Steam.
pub const APP: &str = "431960";

/// Every wallpaper on this computer that Steam or the helper for the Workshop has downloaded. `own` is
/// the folder the helper uses.
pub fn projects(own: &Path) -> Vec<PathBuf> {
    let mut folders = workshop_folders();
    folders.push(own.join(r"workshop\content").join(APP));
    let entries = folders.iter().filter_map(|folder| std::fs::read_dir(folder).ok()).flatten().flatten();
    let mut found: Vec<PathBuf> = entries.map(|entry| entry.path().join(PROJECT_FILE)).filter(|file| file.is_file()).collect();
    found.sort();
    found
}

/// The files all scenes share. They belong to Wallpaper Engine: the ones of its installation, or what
/// the helper has downloaded with the account of the user.
pub fn assets(own: &Path) -> Option<PathBuf> {
    let installed = libraries().into_iter().map(|library| library.join(r"steamapps\common\wallpaper_engine\assets"));
    std::iter::once(own.join(r"wallpaper_engine\assets")).chain(installed).find(|folder| folder.join("shaders").is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_library_path() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t\t\"label\"\t\t\"\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\Games\"\n\t}\n}";
        assert_eq!(
            listed_libraries(vdf),
            [
                PathBuf::from(r"C:\Program Files (x86)\Steam"),
                PathBuf::from(r"D:\Games")
            ]
        );
    }
}
