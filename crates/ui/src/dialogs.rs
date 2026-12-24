//! Dialogs and other programs of Windows.

use std::path::{Path, PathBuf};
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// All kinds of files that can be a wallpaper.
const WALLPAPERS: PCWSTR = w!("*.mp4;*.m4v;*.mov;*.mkv;*.webm;*.avi;*.wmv;*.gif;*.jpg;*.jpeg;*.png;*.bmp;*.webp;*.tif;*.tiff;*.heic;*.avif;*.jxl;project.json");

fn ask(window: HWND, how: FILEOPENDIALOGOPTIONS, title: PCWSTR) -> Result<Vec<PathBuf>> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(dialog.GetOptions()? | how | FOS_FORCEFILESYSTEM)?;
        dialog.SetTitle(title)?;
        if !how.contains(FOS_PICKFOLDERS) {
            let kinds = [
                COMDLG_FILTERSPEC { pszName: w!("Wallpapers"), pszSpec: WALLPAPERS },
                COMDLG_FILTERSPEC { pszName: w!("All files"), pszSpec: w!("*.*") },
            ];
            dialog.SetFileTypes(&kinds)?;
        }
        dialog.Show(Some(window))?;
        let items = dialog.GetResults()?;
        let mut files = Vec::new();
        for index in 0..items.GetCount()? {
            let name = items.GetItemAt(index)?.GetDisplayName(SIGDN_FILESYSPATH)?;
            files.push(PathBuf::from(name.to_string()?));
            CoTaskMemFree(Some(name.0.cast()));
        }
        Ok(files)
    }
}

/// Nothing if the user did not choose anything.
pub fn files(window: HWND) -> Vec<PathBuf> {
    ask(window, FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST, w!("Add wallpapers")).unwrap_or_default()
}

pub fn folder(window: HWND, title: PCWSTR) -> Option<PathBuf> {
    ask(window, FOS_PICKFOLDERS, title).unwrap_or_default().pop()
}

pub fn show_in_folder(file: &Path) {
    unsafe {
        let item = ILCreateFromPathW(&HSTRING::from(file));
        if !item.is_null() {
            let _ = SHOpenFolderAndSelectItems(item, None, 0);
            ILFree(Some(item));
        }
    }
}

/// Opens a page in the browser of the user. Nothing else is ever opened by this.
pub fn visit(address: &str) {
    if address.starts_with("https://") {
        unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(address), None, None, SW_SHOWNORMAL) };
    }
}
