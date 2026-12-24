//! How the window of Lite Engine and other programs tell the service something.
//!
//! What the user has chosen is in files, so there is only little to say: that the files are new, or
//! that something is to be done now. That needs no pipe, no thread and no format, only a message.

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: PCWSTR = w!("LiteEngineService");
/// The number of a [`Word`] is in `wParam`.
pub const MESSAGE: u32 = WM_APP + 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Word {
    /// Settings or library have changed.
    Read = 1,
    Next,
    Back,
    /// Pauses, or goes on.
    Pause,
    Quit,
    /// Is answered with the bits of [`Doing`].
    Ask,
}

impl Word {
    pub fn from(number: usize) -> Option<Self> {
        [Self::Read, Self::Next, Self::Back, Self::Pause, Self::Quit, Self::Ask].into_iter().find(|word| *word as usize == number)
    }
}

/// What the service is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Doing {
    pub shows: bool,
    pub moves: bool,
    /// The user has said so.
    pub paused: bool,
    pub failed: bool,
}

impl Doing {
    /// One bit is always set, since 0 is no answer.
    pub fn bits(self) -> isize {
        1 | (self.shows as isize) << 1 | (self.moves as isize) << 2 | (self.paused as isize) << 3 | (self.failed as isize) << 4
    }

    pub fn from(bits: isize) -> Option<Self> {
        let has = |bit: u32| bits >> bit & 1 == 1;
        has(0).then(|| Self { shows: has(1), moves: has(2), paused: has(3), failed: has(4) })
    }
}

pub fn service() -> Option<isize> {
    unsafe { FindWindowW(CLASS, None) }.ok().map(|window| window.0 as isize)
}

/// False if there is no service.
pub fn say(word: Word) -> bool {
    service().is_some_and(|window| {
        unsafe { PostMessageW(Some(HWND(window as *mut _)), MESSAGE, WPARAM(word as usize), LPARAM(0)) }.is_ok()
    })
}

pub fn ask() -> Option<Doing> {
    let window = HWND(service()? as *mut _);
    let (word, mut answer) = (WPARAM(Word::Ask as usize), 0);
    unsafe { SendMessageTimeoutW(window, MESSAGE, word, LPARAM(0), SMTO_ABORTIFHUNG, 200, Some(&mut answer)) };
    Doing::from(answer as isize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_can_be_told_from_none() {
        assert_eq!(Doing::from(0), None);
        for bits in 0..16 {
            let has = |bit: u32| bits >> bit & 1 == 1;
            let doing = Doing { shows: has(0), moves: has(1), paused: has(2), failed: has(3) };
            assert_eq!(Doing::from(doing.bits()), Some(doing));
        }
    }

    #[test]
    fn unknown_words_are_ignored() {
        assert_eq!(Word::from(Word::Quit as usize), Some(Word::Quit));
        assert_eq!((Word::from(0), Word::from(99)), (None, None));
    }
}
