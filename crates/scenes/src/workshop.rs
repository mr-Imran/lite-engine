//! Talks to the Workshop helper, a separate process that searches the Steam Workshop and
//! downloads from it. It only runs while the Workshop tab or a download needs it.

use crate::Parts;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub const HELPER_FILE: &str = "we-workshop-helper.exe";
const DETACHED_PROCESS: u32 = 0x0000_0008;
const PAGE_SIZE: usize = 50;

/// What a reply answers; the helper answers in order, one line per request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    Status,
    Search { serial: u64, page: u32 },
    States,
    Download(u64),
    Cancel(u64),
    Delete(u64),
    Login,
    LoginPoll,
    LoginCancel,
    Logout,
    Assets,
}

pub struct Reply {
    pub ask: Ask,
    pub value: Value,
}

type Inbox = Arc<Mutex<Vec<Reply>>>;

pub struct Client {
    requests: Option<Sender<(Ask, String)>>,
    inbox: Inbox,
    child: Arc<Mutex<Child>>,
}

impl Client {
    pub fn start(program: &Path, folder: &Path, window: isize, message: u32) -> Result<Self, String> {
        if !program.is_file() {
            return Err("The helper for the Workshop is missing. Please install Lite Engine again.".into());
        }
        std::fs::create_dir_all(folder).map_err(|error| format!("Folder for the Workshop: {error}"))?;
        let mut child = Command::new(program)
            .env("WE_LAYERD_DATA_DIR", folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(DETACHED_PROCESS)
            .spawn()
            .map_err(|error| format!("The helper for the Workshop could not start: {error}"))?;
        let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            return Err("The helper for the Workshop could not start.".into());
        };
        let (requests, queue) = channel::<(Ask, String)>();
        let inbox: Inbox = Arc::default();
        let results = inbox.clone();
        // The helper exits when its input closes, which happens when this thread ends.
        std::thread::Builder::new()
            .name("workshop".into())
            .spawn(move || {
                let mut lines = BufReader::new(output).lines();
                for (ask, request) in queue {
                    let answer = writeln!(input, "{request}")
                        .and_then(|()| input.flush())
                        .ok()
                        .and_then(|()| lines.next()?.ok())
                        .and_then(|line| serde_json::from_str(&line).ok());
                    let lost = answer.is_none();
                    let value = answer.unwrap_or_else(|| {
                        failure("helper_lost", "The Workshop helper stopped. Try again.")
                    });
                    if let Ok(mut inbox) = results.lock() {
                        inbox.push(Reply { ask, value });
                    }
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(window as *mut core::ffi::c_void)),
                            message,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                    if lost {
                        break;
                    }
                }
            })
            .map_err(|error| format!("Workshop: {error}"))?;
        Ok(Self {
            requests: Some(requests),
            inbox,
            child: Arc::new(Mutex::new(child)),
        })
    }

    pub fn ask(&self, ask: Ask, request: &Value) -> bool {
        self.requests
            .as_ref()
            .is_some_and(|requests| requests.send((ask, request.to_string())).is_ok())
    }

    pub fn replies(&self) -> Vec<Reply> {
        self.inbox
            .lock()
            .map(|mut inbox| std::mem::take(&mut *inbox))
            .unwrap_or_default()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.requests = None;
        // A request in flight would hold the helper open, so it is ended rather than awaited.
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn failure(code: &str, message: &str) -> Value {
    json!({ "kind": "error", "code": code, "message": message })
}

pub fn simple(op: &str) -> Value {
    json!({ "op": op })
}

pub fn about(op: &str, id: u64) -> Value {
    json!({ "op": op, "id": id })
}

pub fn states(ids: &[u64]) -> Value {
    json!({ "op": "item_states", "ids": ids })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    pub text: String,
    pub sort: &'static str,
    pub kind: &'static str,
}

impl Query {
    pub fn request(&self, page: u32) -> Value {
        json!({ "op": "search", "query": {
            "search_text": self.text.trim(),
            "sort": self.sort,
            "type_filter": self.kind,
            "age_filter": "everyone",
            "page": page,
        } })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ItemState {
    pub installed: bool,
    pub busy: bool,
    pub done: f64,
    pub total: f64,
}

impl ItemState {
    fn parse(value: Option<&Value>) -> Self {
        let flag = |key: &str| value.and_then(|v| v.flag(key)).unwrap_or(false);
        let number = |key: &str| value.map_or(0.0, |v| v.number(key));
        Self {
            installed: flag("installed"),
            busy: flag("downloading") || flag("download_pending"),
            done: number("bytes_downloaded"),
            total: number("bytes_total"),
        }
    }

    pub fn progress(&self) -> Option<f32> {
        self.busy
            .then(|| (self.done / self.total.max(1.0)).clamp(0.0, 1.0) as f32)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub id: u64,
    pub title: String,
    pub description: String,
    pub preview: String,
    pub tags: Vec<String>,
    pub kind: String,
    pub size: f64,
    pub votes: f64,
    /// Steam's rating from 0 to 1.
    pub score: f64,
    pub state: ItemState,
    pub folder: String,
}

impl Item {
    fn parse(value: &Value) -> Option<Self> {
        let text = |key: &str| value.text(key).to_string();
        let number = |key: &str| value.number(key);
        let id = number("id");
        if id < 1.0 {
            return None;
        }
        let preview = text("preview_url");
        Some(Self {
            id: id as u64,
            title: one_line(&text("title")),
            description: plain(&text("description")),
            preview: if preview.starts_with("https://") {
                preview
            } else {
                String::new()
            },
            tags: value.list("tags").iter().filter_map(Value::as_str).map(one_line).collect(),
            kind: text("wallpaper_type").to_lowercase(),
            size: number("file_size"),
            votes: number("votes_up") + number("votes_down"),
            score: number("score").clamp(0.0, 1.0),
            state: ItemState::parse(value.get("state")),
            folder: text("install_folder"),
        })
    }

    pub fn page_url(&self) -> String {
        format!(
            "https://steamcommunity.com/sharedfiles/filedetails/?id={}",
            self.id
        )
    }
}

fn one_line(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Drops Steam's `[b]…[/b]` markup and bare links from a description.
pub fn plain(raw: &str) -> String {
    let mut out = String::new();
    let mut rest = raw;
    while let Some(start) = rest.find('[') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        match tail.find(']').filter(|end| *end <= 120) {
            Some(end) => rest = &tail[end + 1..],
            None => {
                out.push('[');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    let mut lines: Vec<String> = Vec::new();
    for line in out.lines() {
        let line = line
            .split_whitespace()
            .filter(|word| !word.starts_with("http://") && !word.starts_with("https://"))
            .collect::<Vec<_>>()
            .join(" ");
        if !line.is_empty() || lines.last().is_some_and(|last| !last.is_empty()) {
            lines.push(line);
        }
    }
    lines.join("\n").trim().to_string()
}

pub struct Page {
    pub total: usize,
    pub items: Vec<Item>,
}

impl Page {
    pub fn parse(value: &Value) -> Option<Self> {
        if value.text("kind") != "search_result" {
            return None;
        }
        Some(Self {
            total: value.number("total_matching") as usize,
            // Withdrawn wallpapers come back without a name or files.
            items: value.list("items").iter().filter_map(Item::parse).filter(|item| !item.title.is_empty()).collect(),
        })
    }
}

/// The page to ask for next, or nothing once every match is loaded.
pub fn next_page(loaded_pages: u32, total: usize) -> Option<u32> {
    // Steam refuses to go past this many pages.
    const DEEPEST: usize = 1000;
    ((loaded_pages as usize * PAGE_SIZE) < total && (loaded_pages as usize) < DEEPEST)
        .then_some(loaded_pages + 1)
}

pub struct StateChange {
    pub id: u64,
    pub state: ItemState,
    pub folder: String,
    pub error: String,
}

pub fn state_changes(value: &Value) -> Vec<StateChange> {
    let parse = |entry: &Value| {
        Some(StateChange {
            id: entry.get("id")?.as_u64()?,
            state: ItemState::parse(entry.get("state")),
            folder: entry.text("install_folder").to_string(),
            error: entry.text("error").to_string(),
        })
    };
    match value.text("kind") {
        "item_states" => value.list("states").iter().filter_map(parse).collect(),
        "action_ok" => parse(value).into_iter().collect(),
        _ => Vec::new(),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Account {
    #[default]
    Unknown,
    SignedOut,
    /// Waiting for the Steam app to scan this address as a QR code.
    Scan(String),
    SignedIn { name: String, owner: bool },
}

impl Account {
    /// Reads an auth state, which `status` nests and the auth requests return directly.
    pub fn parse(value: &Value) -> Option<Self> {
        Some(match value.get("state")?.as_str()? {
            "pending_qr" => Self::Scan(value.get("challenge_url")?.as_str()?.to_string()),
            "logged_in" => Self::SignedIn {
                name: value.text("account_name").to_string(),
                // Older helpers do not say; only an explicit "no" is a refusal.
                owner: value.flag("owns_wallpaper_engine") != Some(false),
            },
            _ => Self::SignedOut,
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AssetSync {
    pub running: bool,
    pub progress: f32,
    pub error: String,
}

impl AssetSync {
    pub fn parse(value: &Value) -> Self {
        let number = |key: &str| value.number(key);
        let (done, total) = if number("bytes_total") > 0.0 {
            (number("bytes_downloaded"), number("bytes_total"))
        } else {
            (number("files_completed"), number("files_total"))
        };
        Self {
            running: value.flag("running") == Some(true),
            progress: (done / total.max(1.0)).clamp(0.0, 1.0) as f32,
            error: value.text("error").to_string(),
        }
    }
}

/// The helper's error in words that say what to do.
pub fn problem(value: &Value) -> Option<String> {
    if value.text("kind") != "error" {
        return None;
    }
    let message = value.text("message");
    Some(match value.text("code") {
        "license_required" => {
            "This Steam account does not own Wallpaper Engine, which Steam requires for downloads."
                .into()
        }
        "login_required" | "auth_required" | "not_logged_in" => {
            "Sign in with Steam to download from the Workshop.".into()
        }
        "search_failed" => format!("The Workshop could not be reached. {message}"),
        _ => message.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_search_page_and_skips_broken_entries() {
        let raw = r#"{"kind":"search_result","page":1,"total_matching":120,"cached":false,"items":[
            {"id":3012345678,"title":" Night \n City ","description":"[b]Hi[/b] https://x.y\n\n\n[1] ok","preview_url":"https://images.steamusercontent.com/ugc/1/",
             "tags":["Scene","Cyberpunk"],"wallpaper_type":"Scene","file_size":2048,"votes_up":9,"votes_down":1,"score":0.93,
             "state":{"installed":false,"downloading":true,"bytes_downloaded":50,"bytes_total":200},"install_folder":null},
            {"title":"no id"},{"id":5,"title":"plain http","preview_url":"http://x/y.jpg"}]}"#;
        let page = Page::parse(&serde_json::from_str(raw).unwrap()).unwrap();
        assert_eq!((page.total, page.items.len()), (120, 2));
        let item = &page.items[0];
        assert_eq!(item.id, 3_012_345_678);
        assert_eq!(item.title, "Night City");
        assert_eq!(item.description, "Hi\n\nok");
        assert_eq!(item.state.progress(), Some(0.25));
        assert!(item.page_url().ends_with("?id=3012345678"));
        assert_eq!(page.items[1].preview, "", "previews are only fetched over https");
    }

    #[test]
    fn paging_stops_at_the_last_result() {
        assert_eq!(next_page(1, 120), Some(2));
        assert_eq!(next_page(2, 120), Some(3));
        assert_eq!(next_page(3, 120), None);
        assert_eq!(next_page(1, 50), None);
        assert_eq!(next_page(1000, usize::MAX), None);
    }

    #[test]
    fn accounts_and_errors_are_understood() {
        let parse = |raw: &str| Account::parse(&serde_json::from_str(raw).unwrap());
        assert_eq!(
            parse(r#"{"kind":"auth_status","state":"pending_qr","challenge_url":"https://s.team/q/1"}"#),
            Some(Account::Scan("https://s.team/q/1".into()))
        );
        assert_eq!(
            parse(r#"{"state":"logged_in","account_name":"me","owns_wallpaper_engine":false}"#),
            Some(Account::SignedIn { name: "me".into(), owner: false })
        );
        assert_eq!(parse(r#"{"state":"logged_out"}"#), Some(Account::SignedOut));
        let error = failure("license_required", "x");
        assert!(problem(&error).unwrap().contains("does not own Wallpaper Engine"));
        assert_eq!(problem(&simple("status")), None);
    }

    #[test]
    fn requests_match_the_helper_protocol() {
        let query = Query { text: " sea ".into(), sort: "top_rated", kind: "web" };
        let value = query.request(2);
        assert_eq!(value.text("op"), "search");
        let inner = value.get("query").unwrap();
        assert_eq!(inner.text("search_text"), "sea");
        assert_eq!(inner.number("page"), 2.0);
        assert_eq!(states(&[7]).to_string(), r#"{"ids":[7],"op":"item_states"}"#);
        assert_eq!(about("download", 3_012_345_678).to_string(), r#"{"id":3012345678,"op":"download"}"#);
    }
}
