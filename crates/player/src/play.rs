//! The thread that plays.

use crate::clock::{Clock, Limit};
use crate::gpu::Gpu;
use crate::sound::Sound;
use crate::stage::Stage;
use crate::still::Still;
use crate::video::{About, Next, Picture, Video};
use lite_core::library::Kind;
use lite_core::rules::Run;
use lite_core::settings::{Fit, Playback};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
use windows::Win32::Media::MediaFoundation::{
    MFShutdown, MFStartup, MFSTARTUP_LITE, MF_E_INVALIDMEDIATYPE, MF_E_TOPO_CODEC_NOT_FOUND,
    MF_E_UNSUPPORTED_BYTESTREAM_TYPE, MF_VERSION,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// A window to play on. It has to be there for as long as the player is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub window: isize,
    pub size: (u32, u32),
    pub fit: Fit,
    /// For one picture on several screens: the size of all of them, and where this one begins.
    pub within: Option<((u32, u32), (i32, i32))>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// The first picture is there.
    pub shows: bool,
    pub pictures: u64,
    pub size: (u32, u32),
    /// Why it has ended before it was told to.
    pub failed: Option<String>,
}

/// What the thread is asked to do. Only the latest wish counts, so there is no queue.
#[derive(Clone)]
struct Wish {
    targets: Vec<Target>,
    runs: Vec<Run>,
    playback: Playback,
    sound: bool,
    end: bool,
}

struct Shared {
    wish: Mutex<(Wish, bool)>,
    state: Mutex<State>,
    news: Handle,
    tell: Option<Tell>,
}

/// Gets `message` when the first picture is there, and when the player has ended.
#[derive(Clone, Copy, Debug)]
pub struct Tell {
    pub window: isize,
    pub message: u32,
}

impl Shared {
    fn tell(&self) {
        if let Some(tell) = self.tell {
            let _ = unsafe { PostMessageW(Some(HWND(tell.window as *mut _)), tell.message, WPARAM(0), LPARAM(0)) };
        }
    }
}

pub struct Player {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

struct Handle(HANDLE);

// Handles of the kernel may be used by any thread.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Player {
    /// Starts to play `file` on all `targets`, which appear within `fade` once there is a picture.
    pub fn start(file: PathBuf, targets: Vec<Target>, playback: Playback, fade: Duration, tell: Option<Tell>) -> Result<Self> {
        let runs = vec![Run::Play; targets.len()];
        let wish = Wish { targets, runs, playback, sound: false, end: false };
        let news = Handle(unsafe { CreateEventW(None, false, false, None) }?);
        let shared = Arc::new(Shared { wish: Mutex::new((wish, true)), state: Mutex::default(), news, tell });
        let its = shared.clone();
        let thread = std::thread::Builder::new().name("player".into()).spawn(move || {
            if let Err(error) = prepared(|| Show::new(&its, file, fade)?.run()) {
                lock(&its.state).failed = Some(reason(&error));
            }
            its.tell();
        })?;
        Ok(Self { shared, thread: Some(thread) })
    }

    fn ask(&self, change: impl FnOnce(&mut Wish)) {
        let mut wish = lock(&self.shared.wish);
        change(&mut wish.0);
        wish.1 = true;
        let _ = unsafe { SetEvent(self.shared.news.0) };
    }

    /// How each target is to run, in their order.
    pub fn run(&self, runs: &[Run]) {
        self.ask(|wish| wish.runs = runs.to_vec());
    }

    /// Whether it may be heard now.
    pub fn set_sound(&self, sound: bool) {
        self.ask(|wish| wish.sound = sound);
    }

    pub fn set_playback(&self, playback: &Playback) {
        self.ask(|wish| wish.playback = playback.clone());
    }

    /// New sizes or another fit. The windows have to stay the same.
    pub fn set_targets(&self, targets: &[Target]) {
        self.ask(|wish| wish.targets = targets.to_vec());
    }

    /// Asks it to end without waiting for that.
    pub fn end(&self) {
        self.ask(|wish| wish.end = true);
    }

    pub fn has_ended(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    pub fn state(&self) -> State {
        lock(&self.shared.state).clone()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.end();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Why it does not play, for people.
fn reason(error: &windows::core::Error) -> String {
    let known = match error.code() {
        MF_E_TOPO_CODEC_NOT_FOUND | MF_E_INVALIDMEDIATYPE => {
            "Windows has no decoder for this video. For HEVC and AV1 there are free or cheap extensions in the Microsoft Store."
        }
        MF_E_UNSUPPORTED_BYTESTREAM_TYPE => "This is not a video that Windows can read.",
        code if code == ERROR_FILE_NOT_FOUND.to_hresult() || code == ERROR_PATH_NOT_FOUND.to_hresult() => {
            "The file is not there any more."
        }
        _ => return error.message(),
    };
    known.into()
}

fn prepared(play: impl FnOnce() -> Result<()>) -> Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let done = MFStartup(MF_VERSION, MFSTARTUP_LITE).and_then(|()| {
            let done = play();
            let _ = MFShutdown();
            done
        });
        CoUninitialize();
        done
    }
}

/// Where the pictures come from.
enum Source {
    Video(Video),
    Still(Still),
}

impl Source {
    fn open(file: &Path, gpu: &Gpu) -> Result<Self> {
        match Kind::of(file) {
            Some(Kind::Animation | Kind::Picture) => Still::open(file).map(Self::Still),
            _ => Video::open(file, gpu).map(Self::Video),
        }
    }

    fn about(&self) -> About {
        match self {
            Self::Video(video) => video.about,
            Self::Still(still) => still.about,
        }
    }

    fn moves(&self) -> bool {
        match self {
            Self::Video(_) => true,
            Self::Still(still) => still.moves(),
        }
    }

    fn next(&mut self, gpu: &Gpu) -> Result<Next> {
        match self {
            Self::Video(video) => video.next(),
            Self::Still(still) => still.next(gpu),
        }
    }

    /// Goes back to the beginning. The result is how long the last picture is still to be seen,
    /// if it is at `last`.
    fn rewind(&mut self, last: f64) -> Result<f64> {
        match self {
            Self::Video(video) => {
                video.rewind()?;
                Ok(1.0 / video.about.per_second)
            }
            Self::Still(still) => {
                still.rewind();
                Ok((still.length() - last).max(0.0))
            }
        }
    }
}

/// Nobody should have to wait longer than that until a change can be seen.
const LONG: Duration = Duration::from_millis(100);

struct Show<'a> {
    shared: &'a Shared,
    file: PathBuf,
    fade: Duration,
    wish: Wish,
    gpu: Gpu,
    stages: Vec<Stage>,
    /// Gone while everything rests.
    source: Option<Source>,
    sound: Option<Sound>,
    clock: Clock,
    limit: Limit,
    alarm: Handle,
}

impl<'a> Show<'a> {
    fn new(shared: &'a Shared, file: PathBuf, fade: Duration) -> Result<Self> {
        let wish = lock(&shared.wish).0.clone();
        let window = |target: &Target| HWND(target.window as *mut _);
        let gpu = Gpu::of(wish.targets.first().map(window).unwrap_or_default())?;
        let stages = wish.targets.iter().map(|target| Stage::new(&gpu, *target));
        let stages = stages.collect::<Result<_>>()?;
        let exact = CREATE_WAITABLE_TIMER_HIGH_RESOLUTION;
        let alarm = Handle(unsafe { CreateWaitableTimerExW(None, None, exact, TIMER_ALL_ACCESS.0) }?);
        let clock = Clock::new(Instant::now(), speed(&wish.playback));
        Ok(Self { shared, file, fade, wish, gpu, stages, source: None, sound: None, clock, limit: Limit::default(), alarm })
    }

    fn run(&mut self) -> Result<()> {
        let mut last = 0.0;
        loop {
            self.listen()?;
            if self.wish.end {
                return Ok(());
            }
            if !self.goes_on() {
                self.sound = None;
                if self.best() != Some(Run::Hold) {
                    self.source = None;
                }
                let stopped = self.clock.at(Instant::now());
                self.wait(None);
                self.clock.set(stopped, Instant::now());
                continue;
            }
            let source = match &mut self.source {
                Some(source) => source,
                none => {
                    let source = none.insert(Source::open(&self.file, &self.gpu)?);
                    lock(&self.shared.state).size = source.about().size;
                    self.clock.set(0.0, Instant::now());
                    source
                }
            };
            let (moves, now) = (source.moves(), Instant::now());
            match source.next(&self.gpu)? {
                Next::Picture(picture) => {
                    // It is drawn right after it was decoded and only shown when it is due. So the
                    // graphics chip has everything to do at once and can sleep for the rest.
                    let wanted = self.wanted(picture.at);
                    if wanted {
                        self.draw(&picture)?;
                    }
                    // Something new may come up meanwhile, but the next picture still has to wait for
                    // its time, or everything would run faster while somebody moves a slider.
                    let mut due = self.clock.until(picture.at, Instant::now());
                    while self.wait(Some(due)) {
                        self.listen()?;
                        if !self.goes_on() {
                            break;
                        }
                        due = self.clock.until(picture.at, Instant::now());
                        if wanted {
                            self.draw(&picture)?;
                            if due > LONG {
                                self.show()?;
                            }
                        }
                    }
                    if wanted {
                        self.show()?;
                    }
                    if moves {
                        last = picture.at;
                        self.hear(picture.at)?;
                    } else {
                        // Windows goes on showing it by itself, so its memory is free for others.
                        drop(picture);
                        self.source = None;
                        while !self.wish.end && !self.outdated() {
                            self.wait(None);
                            self.listen()?;
                        }
                    }
                }
                Next::End => {
                    // The last picture has its time as well.
                    let stays = source.rewind(last)? - (self.clock.at(now) - last).clamp(0.0, 1.0);
                    self.clock.set(-stays.max(0.0), now);
                    if let Some(sound) = &self.sound {
                        sound.rewind();
                    }
                }
                Next::Nothing => {}
            }
        }
    }

    /// What the window with the most to do wants.
    fn best(&self) -> Option<Run> {
        self.wish.runs.iter().copied().min_by_key(|run| *run as u8)
    }

    /// Whether there are pictures to show.
    fn goes_on(&self) -> bool {
        match self.best() {
            _ if self.wish.end => false,
            Some(Run::Play | Run::Slow) => true,
            // One picture has to be there, or the desktop would be empty when it is uncovered.
            Some(Run::Hold) => !lock(&self.shared.state).shows,
            _ => false,
        }
    }

    /// Whether a window that somebody can see has another size or other colours than what is in it.
    fn outdated(&self) -> bool {
        self.stages.iter().zip(&self.wish.runs).any(|(stage, run)| matches!(run, Run::Play | Run::Slow) && stage.is_outdated())
    }

    /// Takes up the latest wish.
    fn listen(&mut self) -> Result<()> {
        let mut asked = lock(&self.shared.wish);
        if !std::mem::take(&mut asked.1) {
            return Ok(());
        }
        let before = std::mem::replace(&mut self.wish, asked.0.clone());
        drop(asked);
        for (stage, target) in self.stages.iter_mut().zip(&self.wish.targets) {
            stage.set(*target)?;
        }
        if before.playback.picture != self.wish.playback.picture {
            self.stages.iter_mut().for_each(Stage::renew);
        }
        self.clock.set_speed(speed(&self.wish.playback), Instant::now());
        if !self.wish.sound {
            self.sound = None;
        }
        if let Some(sound) = &self.sound {
            sound.set(self.wish.playback.volume, speed(&self.wish.playback));
        }
        Ok(())
    }

    /// Lets sound and pictures go together. `at` is the picture that is seen now.
    fn hear(&mut self, at: f64) -> Result<()> {
        if self.wish.sound && self.sound.is_none() && matches!(self.source, Some(Source::Video(_))) {
            let sound = Sound::open(&self.file)?;
            sound.set(self.wish.playback.volume, speed(&self.wish.playback));
            self.sound = Some(sound);
        }
        // One without sound is kept as well, or it would be opened again for every picture.
        if let Some(sound) = self.sound.as_mut().filter(|sound| !sound.failed()) {
            if let Some(heard) = sound.follow(at) {
                self.clock.set(heard, Instant::now());
            }
        }
        Ok(())
    }

    /// Sleeps for that long, or until there is something new; then it is true.
    fn wait(&self, long: Option<Duration>) -> bool {
        let handles = [self.shared.news.0, self.alarm.0];
        let count = match long {
            Some(long) if long < Duration::from_micros(300) => return false,
            Some(long) => {
                let ticks = -((long.as_nanos() / 100) as i64);
                let set = unsafe { SetWaitableTimerEx(self.alarm.0, &ticks, 0, None, None, None, 0) };
                if set.is_ok() { 2 } else { return false }
            }
            None => 1,
        };
        unsafe { WaitForMultipleObjects(&handles[..count], false, INFINITE) == WAIT_OBJECT_0 }
    }

    /// Whether a picture is shown at all, or left out to save power.
    fn wanted(&mut self, at: f64) -> bool {
        let Some(source) = &self.source else {
            return false;
        };
        let (about, playback) = (source.about(), &self.wish.playback);
        let chosen = Some(f64::from(playback.frame_limit)).filter(|limit| *limit > 0.0);
        let slow = !self.wish.runs.contains(&Run::Play);
        let most = if slow { Some(chosen.unwrap_or(about.per_second) / 2.0) } else { chosen };
        !source.moves() || self.limit.shows(at / speed(playback), most)
    }

    fn draw(&mut self, picture: &Picture) -> Result<()> {
        let Some(about) = self.source.as_ref().map(Source::about) else {
            return Ok(());
        };
        // The first picture is for all windows, the others only for those that somebody can see.
        let first = !lock(&self.shared.state).shows;
        for (stage, run) in self.stages.iter_mut().zip(&self.wish.runs) {
            if first || matches!(run, Run::Play | Run::Slow) {
                stage.draw(&self.gpu, picture, about, &self.wish.playback.picture)?;
            }
        }
        self.gpu.begin();
        Ok(())
    }

    fn show(&mut self) -> Result<()> {
        self.stages.iter_mut().try_for_each(Stage::show)?;
        let mut state = lock(&self.shared.state);
        state.pictures += 1;
        if !std::mem::replace(&mut state.shows, true) {
            drop(state);
            self.stages.iter().try_for_each(|stage| stage.appear(self.fade))?;
            self.shared.tell();
        }
        Ok(())
    }
}

fn speed(playback: &Playback) -> f64 {
    f64::from(playback.speed.max(1)) / 100.0
}
