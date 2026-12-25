//! Looks for new versions, loads them and hands over to their setup.
//!
//! It asks GitHub at most once a day, and only when the window is opened. Nothing is loaded before
//! the user has said so, and nothing is started that does not have the checksum GitHub has for it.

use crate::hash::{hex, Hash};
use lite_net as net;
use lite_core::home::Home;
use lite_core::release::{self, is_newer, Release, Setup};
use lite_core::store::Sections;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub const OWN: &str = env!("CARGO_PKG_VERSION");
const DAY: u64 = 20 * 3600;

/// What is remembered until the next time.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    /// Seconds since 1970.
    checked: u64,
    release: Option<Release>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    Rest,
    Looking,
    /// How many bytes are there.
    Loading(u64),
    /// The setup runs and waits for this window to close.
    Starts,
    Failed(String),
}

enum Answer {
    Found(Option<Release>),
    Loaded(PathBuf),
    Failed(String),
}

#[derive(Default)]
struct Work {
    done: AtomicU64,
    stop: AtomicBool,
    answer: Mutex<Option<Answer>>,
}

pub struct Updates {
    file: PathBuf,
    /// Where a setup is loaded to.
    folder: PathBuf,
    window: isize,
    message: u32,
    known: Known,
    stage: Stage,
    work: Arc<Work>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

fn load(setup: &Setup, to: &Path, work: &Work, tell: &dyn Fn()) -> Result<(), String> {
    let words = |error: std::io::Error| format!("The file could not be written. {error}");
    std::fs::create_dir_all(to.parent().unwrap_or(to)).map_err(words)?;
    let mut file = std::fs::File::create(to).map_err(words)?;
    let mut hash = Hash::new().map_err(|error| error.message())?;
    let (mut done, mut told, mut problem) = (0u64, 0, None);
    let read = net::read(&setup.address, |piece, _| {
        done += piece.len() as u64;
        problem = file.write_all(piece).err().map(words).or_else(|| hash.add(piece).err().map(|error| error.message()));
        work.done.store(done, Ordering::Relaxed);
        if done - told > setup.size / 100 {
            told = done;
            tell();
        }
        problem.is_none() && done <= setup.size && !work.stop.load(Ordering::Relaxed)
    });
    if let Some(problem) = problem {
        return Err(problem);
    }
    if done <= setup.size {
        read.map_err(|error| format!("It could not be loaded. {}", error.message()))?;
    }
    file.sync_all().map_err(words)?;
    if done != setup.size || hash.end().map(|sum| hex(&sum)).ok().as_ref() != Some(&setup.sha256) {
        return Err("What was loaded is not what GitHub has. It was thrown away.".into());
    }
    Ok(())
}

impl Updates {
    pub fn new(home: &Home, window: isize, message: u32) -> Self {
        let file = home.folder().join("updates.json");
        let mut known: Known = Sections::load(&file).take("updates");
        // It may have been installed since then.
        known.release = known.release.filter(|release| is_newer(&release.version, OWN));
        let folder = home.folder().join("updates");
        let _ = std::fs::remove_dir_all(&folder);
        Self { file, folder, window, message, known, stage: Stage::Rest, work: Arc::default() }
    }

    pub fn stage(&self) -> &Stage {
        &self.stage
    }

    /// The new version, if there is one.
    pub fn found(&self) -> Option<&Release> {
        self.known.release.as_ref()
    }

    pub fn busy(&self) -> bool {
        matches!(self.stage, Stage::Looking | Stage::Loading(_) | Stage::Starts)
    }

    fn begin(&mut self, stage: Stage, job: impl FnOnce(&Work, &dyn Fn()) -> Answer + Send + 'static) {
        self.stage = stage;
        self.work = Arc::default();
        let (work, window, message) = (Arc::clone(&self.work), self.window, self.message);
        std::thread::spawn(move || {
            let tell = || _ = unsafe { PostMessageW(Some(HWND(window as *mut _)), message, WPARAM(0), LPARAM(0)) };
            let answer = job(&work, &tell);
            *work.answer.lock().unwrap() = Some(answer);
            tell();
        });
    }

    /// Asks GitHub, if it is time to or if the user wants it.
    pub fn look(&mut self, by_hand: bool) {
        if self.busy() || !by_hand && now().saturating_sub(self.known.checked) < DAY {
            return;
        }
        self.begin(Stage::Looking, |_, _| match net::get(release::LATEST, 1 << 20) {
            Ok(answer) => Answer::Found(release::read(&answer)),
            // As long as nothing has been released there is nothing to be found.
            Err(error) if error.message().contains("404") => Answer::Found(None),
            Err(error) => Answer::Failed(format!("GitHub could not be asked. {}", error.message())),
        });
    }

    /// Loads the new version. It is started by [`Self::answers`] when it is there.
    pub fn load(&mut self) {
        let Some((version, setup)) = self.found().and_then(|release| Some((release.version.clone(), release.setup.clone()?))) else {
            return;
        };
        if self.busy() {
            return;
        }
        let to = self.folder.join(format!("LiteEngine-{version}-Setup.exe"));
        self.begin(Stage::Loading(0), move |work, tell| match load(&setup, &to, work, tell) {
            Ok(()) => Answer::Loaded(to),
            Err(why) => {
                let _ = std::fs::remove_file(&to);
                Answer::Failed(why)
            }
        });
    }

    pub fn stop(&mut self) {
        self.work.stop.store(true, Ordering::Relaxed);
        (self.stage, self.work) = (Stage::Rest, Arc::default());
    }

    /// What the threads have found out. The result is a setup that is to be started now.
    pub fn answers(&mut self) -> Option<PathBuf> {
        let answer = self.work.answer.lock().unwrap().take();
        match answer {
            None => {
                if let Stage::Loading(done) = &mut self.stage {
                    *done = self.work.done.load(Ordering::Relaxed);
                }
            }
            Some(Answer::Found(release)) => {
                self.stage = Stage::Rest;
                self.known = Known { checked: now(), release: release.filter(|release| is_newer(&release.version, OWN)) };
                let mut sections = Sections::default();
                sections.put("updates", &self.known);
                let _ = sections.save(&self.file);
            }
            Some(Answer::Loaded(setup)) => {
                self.stage = Stage::Starts;
                return Some(setup);
            }
            Some(Answer::Failed(why)) => self.stage = Stage::Failed(why),
        }
        None
    }

    pub fn failed(&mut self, why: String) {
        self.stage = Stage::Failed(why);
    }

    /// What is said about it on the page of the settings.
    pub fn says(&self) -> String {
        match (&self.stage, self.found()) {
            (Stage::Failed(why), _) => why.clone(),
            (Stage::Looking, _) => "Asking GitHub…".into(),
            (Stage::Starts, _) => "The setup takes over now.".into(),
            (Stage::Loading(done), Some(Release { setup: Some(setup), .. })) => {
                format!("{:.1} of {:.1} MB", *done as f64 / 1e6, setup.size as f64 / 1e6)
            }
            (_, Some(release)) => format!("Version {} is there. You have {OWN}.", release.version),
            _ if self.known.checked == 0 => "Not looked for yet.".into(),
            _ => match now().saturating_sub(self.known.checked) / 3600 {
                0 => "This is the newest version.".into(),
                hours @ 1..48 => format!("This was the newest version {hours} h ago."),
                hours => format!("This was the newest version {} days ago.", hours / 24),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_it_knows_is_kept_and_what_was_loaded_is_not() {
        let folder = std::env::temp_dir().join(format!("lite-ui-updates-{}", std::process::id()));
        let home = Home::at(&folder);
        std::fs::create_dir_all(folder.join("updates")).unwrap();
        std::fs::write(folder.join("updates").join("old-Setup.exe"), "x").unwrap();
        let mut updates = Updates::new(&home, 0, 0);
        assert!(!folder.join("updates").exists());
        assert_eq!((updates.says().as_str(), updates.found()), ("Not looked for yet.", None));

        let release = Release { version: "99.0.0".into(), ..Release::default() };
        *updates.work.answer.lock().unwrap() = Some(Answer::Found(Some(release.clone())));
        assert_eq!(updates.answers(), None);
        assert_eq!(Updates::new(&home, 0, 0).found(), Some(&release));
        // Asked a moment ago: not again by itself.
        updates.look(false);
        assert!(!updates.busy());

        *updates.work.answer.lock().unwrap() = Some(Answer::Found(Some(Release { version: OWN.into(), ..Release::default() })));
        updates.answers();
        assert_eq!((updates.found(), updates.says().as_str()), (None, "This is the newest version."));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
