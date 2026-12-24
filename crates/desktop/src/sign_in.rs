//! Starting together with Windows.

use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::System::Registry::*;

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Where the task manager notes what the user has turned off there.
const ALLOWED: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const NAME: PCWSTR = w!("LiteEngine");

fn has(place: PCWSTR, kind: REG_ROUTINE_FLAGS, into: Option<&mut [u8]>) -> bool {
    let mut size = into.as_ref().map_or(0, |room| room.len() as u32);
    let room = into.map(|room| room.as_mut_ptr().cast());
    unsafe { RegGetValueW(HKEY_CURRENT_USER, place, NAME, kind, None, room, Some(&mut size)) }.is_ok()
}

/// Whether Windows starts it, which can also be turned off in the task manager.
pub fn starts() -> bool {
    let mut note = [0; 12];
    let refused = has(ALLOWED, RRF_RT_REG_BINARY, Some(&mut note)) && note[0] & 1 == 1;
    has(RUN, RRF_RT_REG_SZ, None) && !refused
}

/// `command` is what Windows runs then, or nothing.
pub fn set(command: Option<&str>) -> Result<()> {
    unsafe {
        if let Some(command) = command {
            let letters: Vec<u16> = HSTRING::from(command).iter().copied().chain([0]).collect();
            let size = letters.len() as u32 * 2;
            RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, Some(letters.as_ptr().cast()), size).ok()?;
            // Turned on here, it should also work if it was turned off there before.
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, ALLOWED, NAME);
        } else if has(RUN, RRF_RT_ANY, None) {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME).ok()?;
        }
        Ok(())
    }
}
