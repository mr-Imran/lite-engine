//! Keeps the program that draws scenes and web pages the way it is wanted.
//!
//! It is only there while such a wallpaper is on a screen. [`Engine::apply`] says what is to be seen,
//! and a thread sees to it. That thread sleeps until something new is wanted or the program ends.

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::Owned;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub const PROGRAM: &str = "we-layerd.exe";
const RENDERER: &str = "wallpaper-engine-renderer.dll";
/// Keeps it apart from another copy that somebody uses on its own.
const INSTANCE: &str = "liteengine";
const PROBE: Duration = Duration::from_millis(250);
const READY: Duration = Duration::from_secs(30);
/// If it ends by itself: how long to wait before the next try. After the last one it is given up.
const WAITS: [u64; 3] = [1, 5, 20];
const NO_ASSETS: &str = "Scenes need files that belong to Wallpaper Engine. Install it with Steam, or sign in on the page Workshop to get them.";
/// What happened longer ago than this has nothing to do with it any more.
const RELATED: Duration = Duration::from_secs(120);

/// What one screen shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    /// As Windows calls it, such as `DISPLAY1`.
    pub name: String,
    /// The folder with `project.json`.
    pub folder: PathBuf,
    pub paused: bool,
    pub muted: bool,
    pub volume: u8,
    pub speed: u16,
    pub fps: u16,
    /// `cover`, `fit`, `stretch` or `center`.
    pub fit: &'static str,
    /// What the user has changed about the wallpaper.
    pub values: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub outputs: Vec<Output>,
    /// The files that all scenes share, if they are on this computer.
    pub assets: Option<PathBuf>,
    /// Web pages do without them.
    pub needs_assets: bool,
    /// Scenes may follow the pointer.
    pub interactive: bool,
    /// Scenes may move to what can be heard.
    pub hears: bool,
    /// The window everything is in. If that is another one, the Explorer was started again and all
    /// windows are gone.
    pub desktop: isize,
}

fn quoted(text: &str) -> String {
    // What JSON does to letters is understood by TOML as well.
    Value::from(text).to_string()
}

impl Plan {
    fn document(&self, renderer: &Path, folder: &Path) -> String {
        use std::fmt::Write;
        let path = |path: &Path| quoted(&path.to_string_lossy());
        // The program insists on a folder, even if there is nothing in it.
        let assets = self.assets.clone().unwrap_or_else(|| folder.to_owned());
        let mut text = format!(
            "[general]\ninteractive = {}\n\n[renderer]\nlibrary_path = {}\nassets_path = {}\ncache_path = {}\nsource = \"\"\n\n\
             [integrations]\nmedia = false\naudio_spectrum = {}\n\n\
             [rules]\nfocused = \"keep\"\nmaximized = \"keep\"\nfullscreen = \"keep\"\n",
            self.interactive,
            path(renderer),
            path(&assets),
            path(&folder.join("cache")),
            self.hears,
        );
        for output in &self.outputs {
            let name = quoted(&output.name);
            let options = json!({ "version": 1, "scene": { "userProperties": output.values } });
            let _ = write!(
                text,
                "\n[outputs.{name}]\nsource = {}\npaused = {}\n\n[outputs.{name}.overrides]\nfps = {}\nspeed_percent = {}\n\
                 volume_percent = {}\nmuted = {}\nfill_mode = {}\noptions_json = {}\n",
                path(&output.folder),
                output.paused,
                output.fps.clamp(1, 240),
                output.speed.clamp(10, 400),
                output.volume.min(100),
                output.muted,
                quoted(output.fit),
                quoted(&options.to_string()),
            );
        }
        text
    }

    /// Which wallpaper is where. Everything else can change while it goes on.
    fn sources(&self) -> Vec<(&str, &Path)> {
        self.outputs.iter().map(|output| (output.name.as_str(), output.folder.as_path())).collect()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Off,
    Starts,
    Runs,
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub phase: Phase,
    /// In words for people.
    pub why: String,
}

#[derive(Default)]
struct Wish {
    plan: Option<Plan>,
    /// One more for every time the user wants it to be tried again.
    tries: u32,
    quit: bool,
    state: State,
}

struct Shared {
    wish: Mutex<Wish>,
    news: Owned<HANDLE>,
    /// All of its processes, also the browsers of web pages. They end together with this handle.
    job: Owned<HANDLE>,
    window: isize,
    message: u32,
}

// The handles are only waited for, set and asked, which any thread may do.
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

impl Shared {
    fn wish(&self) -> MutexGuard<'_, Wish> {
        self.wish.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wake(&self) {
        let _ = unsafe { SetEvent(*self.news) };
    }

    fn say(&self, phase: Phase, why: &str) {
        let state = State { phase, why: why.into() };
        if std::mem::replace(&mut self.wish().state, state.clone()) != state {
            let _ = unsafe { PostMessageW(Some(HWND(self.window as *mut _)), self.message, WPARAM(0), LPARAM(0)) };
        }
    }
}

pub struct Engine {
    folder: PathBuf,
    window: isize,
    message: u32,
    running: Option<(Arc<Shared>, JoinHandle<()>)>,
}

impl Engine {
    /// `folder` is for its files. `window` gets `message` when [`Engine::state`] has changed.
    pub fn new(folder: PathBuf, window: isize, message: u32) -> Self {
        Self { folder, window, message, running: None }
    }

    /// Whether this computer has the program at all.
    pub fn is_there() -> bool {
        program().is_some()
    }

    pub fn state(&self) -> State {
        self.running.as_ref().map(|(shared, _)| shared.wish().state.clone()).unwrap_or_default()
    }

    /// `None` ends the program and frees everything it had.
    pub fn apply(&mut self, plan: Option<Plan>) {
        let Some(plan) = plan else {
            self.end();
            return;
        };
        if self.running.is_none() {
            self.running = self.start().ok();
        }
        if let Some((shared, _)) = &self.running {
            if shared.wish().plan.as_ref() != Some(&plan) {
                shared.wish().plan = Some(plan);
                shared.wake();
            }
        }
    }

    /// Another try after it was given up.
    pub fn again(&self) {
        if let Some((shared, _)) = &self.running {
            shared.wish().tries += 1;
            shared.wake();
        }
    }

    /// Whether a process belongs to it.
    pub fn owns(&self, process: u32) -> bool {
        let Some((shared, _)) = &self.running else {
            return false;
        };
        let mut inside = windows::core::BOOL(0);
        unsafe {
            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process)
                .map(|process| Owned::new(process))
                .and_then(|process| IsProcessInJob(*process, Some(*shared.job), &mut inside))
        }
        .is_ok_and(|()| inside.as_bool())
    }

    fn start(&self) -> windows::core::Result<(Arc<Shared>, JoinHandle<()>)> {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let shared = unsafe {
            let job = Owned::new(CreateJobObjectW(None, None)?);
            let size = size_of_val(&limits) as u32;
            SetInformationJobObject(*job, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size)?;
            let news = Owned::new(CreateEventW(None, false, false, None)?);
            Arc::new(Shared { wish: Mutex::default(), news, job, window: self.window, message: self.message })
        };
        let mut worker = Worker { folder: self.folder.clone(), shared: shared.clone(), process: None };
        let thread = std::thread::Builder::new().name("engine".into()).spawn(move || worker.run())?;
        Ok((shared, thread))
    }

    /// The thread asks the program to end and does not need anybody to wait for it.
    fn end(&mut self) {
        if let Some((shared, _)) = self.running.take() {
            shared.wish().quit = true;
            shared.wake();
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let thread = self.running.take().map(|(shared, thread)| {
            shared.wish().quit = true;
            shared.wake();
            thread
        });
        // Everything ends here, so this once there is time for a clean end. It has its own limit.
        let _ = thread.map(JoinHandle::join);
    }
}

struct Process {
    child: Child,
    plan: Plan,
    document: String,
    /// Not everything is on the screen yet, since then.
    starts: Option<Instant>,
}

struct Worker {
    folder: PathBuf,
    shared: Arc<Shared>,
    process: Option<Process>,
}

impl Worker {
    fn run(&mut self) {
        let mut tries = 0;
        let mut ends: Vec<Instant> = Vec::new();
        let mut ran = false;
        // The wallpapers that did not work, and when to try them again, if at all.
        let mut failed: Option<(Plan, Option<Instant>)> = None;
        loop {
            let (plan, wanted, quit) = {
                let wish = self.shared.wish();
                (wish.plan.clone(), wish.tries, wish.quit)
            };
            if quit {
                self.stop();
                return;
            }
            if std::mem::replace(&mut tries, wanted) != wanted {
                failed = None;
                ends.clear();
            }
            if let Some(plan) = &plan {
                let same = |(known, _): &&(Plan, _)| known.desktop == plan.desktop && known.sources() == plan.sources();
                let waits = failed.as_ref().filter(same).is_some_and(|(_, again)| again.is_none_or(|again| Instant::now() < again));
                if !waits {
                    failed = None;
                    if let Err(why) = self.make(plan) {
                        self.stop();
                        self.shared.say(Phase::Failed, &why);
                        failed = Some((plan.clone(), None));
                    }
                }
            }
            if self.wait(failed.as_ref().and_then(|(_, again)| *again)) {
                let why = self.ended();
                ends.retain(|end| end.elapsed() < RELATED);
                // One that never got anywhere will not do so the next time either.
                let more = if std::mem::take(&mut ran) { &WAITS[..] } else { &WAITS[..1] };
                let again = more.get(ends.len()).map(|seconds| Instant::now() + Duration::from_secs(*seconds));
                ends.push(Instant::now());
                self.shared.say(if again.is_some() { Phase::Starts } else { Phase::Failed }, &why);
                failed = plan.map(|plan| (plan, again));
            } else if self.process.as_ref().is_some_and(|process| process.starts.is_some()) {
                self.probe();
                ran |= self.shared.wish().state.phase == Phase::Runs;
            }
        }
    }

    /// Waits for something to do. True if the program has ended by itself.
    fn wait(&self, again: Option<Instant>) -> bool {
        let mut limit = again.map(|again| again.saturating_duration_since(Instant::now()));
        let mut handles = vec![*self.shared.news];
        if let Some(process) = &self.process {
            handles.push(HANDLE(process.child.as_raw_handle()));
            if process.starts.is_some() {
                limit = Some(limit.map_or(PROBE, |limit| limit.min(PROBE)));
            }
        }
        let limit = limit.map_or(INFINITE, |limit| limit.as_millis() as u32 + 1);
        unsafe { WaitForMultipleObjects(&handles, false, limit) }.0 == WAIT_OBJECT_0.0 + 1
    }

    /// Brings the program to what the plan says, in place if that is possible.
    fn make(&mut self, plan: &Plan) -> Result<(), String> {
        let (program, renderer) = program().ok_or("The program for scenes is missing. Please install Lite Engine again.")?;
        if plan.needs_assets && plan.assets.is_none() {
            return Err(NO_ASSETS.into());
        }
        let document = plan.document(&renderer, &self.folder);
        if let Some(process) = self.process.as_mut().filter(|process| process.plan.desktop == plan.desktop) {
            if process.document == document {
                return Ok(());
            }
            let file = self.write(&document)?;
            let answer = ask(&format!("switch-config {}", file.display()));
            if answer.is_ok_and(|answer| !answer.trim_start().starts_with("ERR")) {
                let process = self.process.as_mut().ok_or("")?;
                let other = process.plan.sources() != plan.sources();
                (process.plan, process.document) = (plan.clone(), document);
                if other {
                    process.starts = Some(Instant::now());
                    self.shared.say(Phase::Starts, "");
                }
                return Ok(());
            }
            // It does not answer, or does not like it. A new one will.
        }
        self.stop();
        let file = self.write(&document)?;
        let child = self.launch(&program, &file).map_err(|error| format!("The program for scenes could not start: {error}"))?;
        self.process = Some(Process { child, plan: plan.clone(), document, starts: Some(Instant::now()) });
        self.shared.say(Phase::Starts, "");
        Ok(())
    }

    fn write(&self, document: &str) -> Result<PathBuf, String> {
        let file = self.folder.join("engine.toml");
        let done = std::fs::create_dir_all(&self.folder).and_then(|()| std::fs::write(&file, document));
        done.map(|()| file).map_err(|error| format!("The settings for the scene could not be saved: {error}"))
    }

    fn launch(&self, program: &Path, file: &Path) -> std::io::Result<Child> {
        let mut command = Command::new(program);
        command.arg("run").arg("--config").arg(file);
        command.current_dir(program.parent().unwrap_or(Path::new(".")));
        command.env("WE_LAYERD_INSTANCE", INSTANCE).env("WE_LAYERD_DATA_DIR", &self.folder);
        if let Some(class) = std::env::var_os("LITE_ENGINE_DESKTOP") {
            command.env("WE_LAYERD_DESKTOP_CLASS", class);
        }
        // The icons lie over the page, which the browser takes for being covered; it would stop after
        // a few seconds.
        let browser = "--autoplay-policy=no-user-gesture-required --disable-features=CalculateNativeWinOcclusion --disable-background-networking";
        command.env("WEBVIEW2_USER_DATA_FOLDER", self.folder.join("webview2")).env("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", browser);
        let log = self.log().map_or_else(|_| Stdio::null(), Stdio::from);
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(log);
        // What the user works with comes first.
        command.creation_flags((DETACHED_PROCESS | BELOW_NORMAL_PRIORITY_CLASS).0);
        let mut child = command.spawn()?;
        if let Err(error) = unsafe { AssignProcessToJobObject(*self.shared.job, HANDLE(child.as_raw_handle())) } {
            let _ = child.kill();
            return Err(error.into());
        }
        Ok(child)
    }

    fn log(&self) -> std::io::Result<std::fs::File> {
        let file = self.folder.join("engine.log");
        let _ = std::fs::rename(&file, self.folder.join("engine.before.log"));
        std::fs::File::create(file)
    }

    /// Asks whether everything is on the screen by now.
    fn probe(&mut self) {
        let Some(process) = &mut self.process else {
            return;
        };
        // The way to talk to it is there a moment after it was started.
        let report = ask("status").map(|text| Report::parse(&text)).unwrap_or_default();
        let late = process.starts.is_some_and(|starts| starts.elapsed() > READY);
        let (phase, why) = match report.judge(&process.plan.outputs) {
            Some(Ok(())) => (Phase::Runs, String::new()),
            Some(Err(why)) => (Phase::Failed, explain(&why)),
            None if late => (Phase::Failed, "It has started, but nothing is to be seen after 30 seconds.".into()),
            None => return,
        };
        // It goes on even if one screen has failed, since the others may be fine.
        process.starts = None;
        self.shared.say(phase, &why);
    }

    fn ended(&mut self) -> String {
        let code = self.process.take().and_then(|mut process| process.child.wait().ok()?.code()).unwrap_or(0);
        let log = std::fs::read(self.folder.join("engine.log")).unwrap_or_default();
        last_error(&String::from_utf8_lossy(&log)).map_or_else(|| format!("The program for scenes has ended by itself (0x{code:08X})."), |why| explain(&why))
    }

    fn stop(&mut self) {
        let Some(mut process) = self.process.take() else {
            return;
        };
        // If it is asked, it gives the desktop back and closes its browsers.
        let patience = Duration::from_millis(if ask("stop").is_ok() { 1500 } else { 0 });
        let asked = Instant::now();
        while asked.elapsed() < patience && matches!(process.child.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(15));
        }
        let _ = process.child.kill();
        let _ = process.child.wait();
    }
}

/// The program and its renderer: in the folder `engine` next to us.
fn program() -> Option<(PathBuf, PathBuf)> {
    let own = std::env::var_os("LITE_ENGINE_SCENES").map(PathBuf::from);
    let folder = own.or_else(|| Some(std::env::current_exe().ok()?.parent()?.join("engine")))?;
    let files = (folder.join(PROGRAM), folder.join(RENDERER));
    (files.0.is_file() && files.1.is_file()).then_some(files)
}

/// The program that searches the Workshop, if it is there.
pub fn helper() -> Option<PathBuf> {
    let helper = program()?.0.with_file_name(crate::workshop::HELPER_FILE);
    helper.is_file().then_some(helper)
}

/// One question, one answer. Only for the thread: if the program hangs, this waits as well.
fn ask(question: &str) -> std::io::Result<String> {
    const BUSY: Option<i32> = Some(231);
    let user = std::env::var("USERNAME").unwrap_or_else(|_| "default".into()).to_ascii_lowercase();
    let user = user.replace(|letter: char| !letter.is_ascii_alphanumeric() && letter != '-' && letter != '_', "_");
    let path = format!(r"\\.\pipe\we-layerd-control-{user}-{INSTANCE}");
    let mut tries = 0;
    let mut pipe = loop {
        match std::fs::OpenOptions::new().read(true).write(true).open(&path) {
            Err(error) if error.raw_os_error() == BUSY && tries < 40 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(25));
            }
            done => break done?,
        }
    };
    pipe.write_all(question.as_bytes())?;
    let mut answer = Vec::new();
    // The other end closes as soon as everything is written, which counts as an error here.
    match pipe.take(1024 * 1024).read_to_end(&mut answer) {
        Err(error) if answer.is_empty() => Err(error),
        _ => Ok(String::from_utf8_lossy(&answer).into_owned()),
    }
}

/// What the program says about a screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Seen {
    name: String,
    ready: bool,
    pictures: u64,
    error: String,
}

/// The few parts of its answer to `status` that matter here. New parts do no harm.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Report {
    error: String,
    outputs: Vec<Seen>,
}

impl Report {
    fn parse(text: &str) -> Self {
        let (mut report, mut part) = (Self::default(), "");
        for line in text.lines().map(str::trim) {
            if line.starts_with('[') {
                part = line;
                if part == "[runtime]" || part.ends_with(".runtime]") {
                    report.outputs.push(Seen::default());
                }
            } else if let Some((key, value)) = line.split_once(" = ") {
                if part == "[orchestrator]" {
                    if key == "error" {
                        report.error = unquote(value);
                    }
                } else if let Some(output) = report.outputs.last_mut() {
                    match key {
                        "output_name" => output.name = unquote(value),
                        "configured" => output.ready = value == "true",
                        "presented" => output.pictures = value.parse().unwrap_or(0),
                        "last_error" => output.error = unquote(value),
                        _ => {}
                    }
                }
            }
        }
        report
    }

    /// `None` as long as something is missing that may still come.
    fn judge(&self, wanted: &[Output]) -> Option<Result<(), String>> {
        if !self.error.is_empty() {
            return Some(Err(self.error.clone()));
        }
        let mut ready = true;
        for output in wanted {
            match self.outputs.iter().find(|seen| seen.name == output.name) {
                Some(seen) if !seen.error.is_empty() => return Some(Err(seen.error.clone())),
                // One that is paused never shows a new picture.
                Some(seen) => ready &= seen.ready && (output.paused || seen.pictures > 0),
                None => ready = false,
            }
        }
        ready.then_some(Ok(()))
    }
}

fn unquote(raw: &str) -> String {
    let raw = raw.trim();
    if let Some(literal) = raw.strip_prefix('\'').and_then(|text| text.strip_suffix('\'')) {
        return literal.to_string();
    }
    let Some(body) = raw.strip_prefix('"').and_then(|text| text.strip_suffix('"')) else {
        return raw.to_string();
    };
    let mut out = String::with_capacity(body.len());
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'r' | 't') => out.push(' '),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// The last error in its log, without the time and the colours.
fn last_error(log: &str) -> Option<String> {
    log.lines().rev().map(strip_ansi).find_map(|line| {
        let found = line.split_once("Error: ").or_else(|| line.split_once(" ERROR "));
        found.map(|(_, message)| message.trim().to_string())
    })
}

fn strip_ansi(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Turns the engine's developer-facing errors into something a person can act on.
fn explain(error: &str) -> String {
    let lower = error.to_ascii_lowercase();
    if lower.contains("webview2") {
        return format!(
            "Web pages as wallpaper need the WebView2 Runtime of Microsoft Edge. Details: {}",
            shorten(error)
        );
    }
    if lower.contains("vulkan") || lower.contains("vk_") {
        return format!(
            "Scenes need a graphics driver with Vulkan 1.1 or newer. Details: {}",
            shorten(error)
        );
    }
    if lower.contains("assets") {
        return format!("{NO_ASSETS} Details: {}", shorten(error));
    }
    shorten(error)
}

fn shorten(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() > 240 {
        text.chars().take(239).collect::<String>() + "…"
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(name: &str, paused: bool) -> Output {
        let folder = PathBuf::from(r"C:\w\it's");
        let values = BTreeMap::from([("glow".to_string(), Value::Bool(true))]);
        Output { name: name.into(), folder, paused, muted: false, volume: 150, speed: 100, fps: 60, fit: "cover", values }
    }

    fn plan(outputs: Vec<Output>) -> Plan {
        Plan { outputs, assets: None, needs_assets: false, interactive: true, hears: false, desktop: 1 }
    }

    #[test]
    fn the_document_is_what_the_program_expects() {
        let text = plan(vec![output("DISPLAY1", true)]).document(Path::new(r"C:\P F\r.dll"), Path::new(r"C:\c"));
        for part in [
            "[outputs.\"DISPLAY1\"]",
            r#"library_path = "C:\\P F\\r.dll""#,
            r#"source = "C:\\w\\it's""#,
            "paused = true",
            "volume_percent = 100",
            "fill_mode = \"cover\"",
            r#"\"userProperties\":{\"glow\":true}"#,
        ] {
            assert!(text.contains(part), "{part} is missing in {text}");
        }
    }

    #[test]
    fn it_runs_when_every_screen_shows_something() {
        let seen = |name: &str, ready, pictures, error: &str| Seen { name: name.into(), ready, pictures, error: error.into() };
        let judge = |outputs: Vec<Seen>| Report { error: String::new(), outputs }.judge(&[output("DISPLAY1", false), output("DISPLAY2", true)]);
        assert_eq!(judge(vec![]), None);
        assert_eq!(judge(vec![seen("DISPLAY1", true, 0, ""), seen("DISPLAY2", true, 0, "")]), None);
        assert_eq!(judge(vec![seen("DISPLAY1", true, 1, ""), seen("DISPLAY2", true, 0, "")]), Some(Ok(())));
        assert_eq!(judge(vec![seen("DISPLAY3", false, 0, "not ours"), seen("DISPLAY1", false, 0, "no device")]), Some(Err("no device".into())));
    }

    #[test]
    fn its_answers_are_understood() {
        let one = Report::parse("[orchestrator]\nphase = \"running\"\n\n[runtime]\noutput_name = \"DISPLAY1\"\nsource = 'C:\\w\\1'\n\n[presentation]\nconfigured = true\npresented = 4\nlast_error = \"\"");
        assert_eq!(one.outputs, [Seen { name: "DISPLAY1".into(), ready: true, pictures: 4, error: String::new() }]);
        let two = Report::parse("[output_runtime.\"DISPLAY1\".runtime]\noutput_name = \"DISPLAY1\"\n[output_runtime.\"DISPLAY1\".presentation]\nconfigured = false\nlast_error = \"no \\\"assets\\\"\"\n[output_runtime.\"DISPLAY2\".runtime]\noutput_name = \"DISPLAY2\"");
        assert_eq!((two.outputs.len(), two.outputs[0].error.as_str()), (2, "no \"assets\""));
    }

    #[test]
    fn the_last_error_is_found_in_the_log() {
        let log = "12:00 INFO start\n12:01 \u{1b}[31mERROR\u{1b}[0m vk_init failed\n12:02 INFO end";
        let found = last_error(log).unwrap();
        assert_eq!(found, "vk_init failed");
        assert!(explain(&found).contains("Vulkan"));
        assert_eq!(last_error("nothing"), None);
    }
}
