//! What the window shows and changes: settings and library, in memory and on the disk.

use lite_core::home::Home;
use lite_core::library::{Item, Kind, Library};
use lite_core::settings::{Settings, Shown, Spread};
use lite_core::store::Sections;
use lite_desktop::screens::{screens, Screen};
use lite_desktop::talk::{self, Doing, Word};
use lite_scenes::project::{self, ProjectType};
use lite_scenes::steam;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// While something is pulled, the wallpaper follows at this pace.
const PACE: Duration = Duration::from_millis(120);

pub struct Model {
    pub home: Home,
    pub settings: Settings,
    pub library: Library,
    pub screens: Vec<Screen>,
    pub doing: Doing,
    /// Which screen is being changed; `None` is all of them.
    pub screen: Option<usize>,
    /// The groups in the file, with those that only other versions know.
    kept: Sections,
    saved: (Settings, Library),
    last: Instant,
    /// Starts the service.
    start: fn(),
}

impl Model {
    pub fn new(home: Home, start: fn()) -> Self {
        let mut kept = Sections::load(&home.settings());
        let settings = Settings::read(&mut kept);
        let library: Library = Sections::load(&home.library()).take("library");
        let saved = (settings.clone(), library.clone());
        let mut model = Self {
            home,
            settings,
            library,
            screens: Vec::new(),
            doing: Doing::default(),
            screen: None,
            kept,
            saved,
            last: Instant::now() - PACE,
            start,
        };
        model.look();
        model
    }

    /// The groups that could not be read when the window was opened.
    pub fn lost(&self) -> &[String] {
        &self.kept.lost
    }

    pub fn look(&mut self) {
        self.screens = screens();
        self.screen = self.screen.filter(|screen| *screen < self.screens.len());
        self.doing = talk::ask().unwrap_or_default();
    }

    /// Saves what has changed and tells the service. True if that has to wait a little.
    pub fn save(&mut self, held: bool) -> Result<bool, std::io::Error> {
        if self.saved.0 == self.settings && self.saved.1 == self.library {
            return Ok(false);
        }
        if held && self.last.elapsed() < PACE {
            return Ok(true);
        }
        self.last = Instant::now();
        if self.saved.1 != self.library {
            let mut sections = Sections::default();
            sections.put("library", &self.library);
            sections.save(&self.home.library())?;
        }
        if self.saved.0 != self.settings {
            self.settings.write(&mut self.kept);
            self.kept.save(&self.home.settings())?;
        }
        self.saved = (self.settings.clone(), self.library.clone());
        let wanted = &self.settings;
        let wanted = wanted.wallpaper.running || wanted.taskbar.active || wanted.widgets.active || wanted.readout.active;
        if !talk::say(Word::Read) && wanted {
            (self.start)();
        }
        Ok(false)
    }

    pub fn say(&mut self, word: Word) {
        if !talk::say(word) {
            (self.start)();
        }
    }

    fn name(&self) -> String {
        let each = self.settings.wallpaper.spread == Spread::Each;
        self.screen.filter(|_| each).map(|screen| self.screens[screen].name.clone()).unwrap_or_default()
    }

    /// What is chosen for the screens that are being changed.
    pub fn shown(&self) -> Shown {
        self.settings.wallpaper.on(&self.name())
    }

    pub fn show(&mut self, item: &str) {
        let shown = Shown { item: Some(item.into()), ..self.shown() };
        self.put(shown);
        self.settings.wallpaper.running = true;
        // One that was chosen by hand is not to be changed by the clock a moment later.
        self.settings.rotation.active = false;
        self.settings.day_night.active = false;
    }

    pub fn put(&mut self, shown: Shown) {
        let name = self.name();
        if name.is_empty() {
            self.settings.wallpaper.screens.clear();
        }
        self.settings.wallpaper.screens.insert(name, shown);
    }

    /// The numbers of the screens that show this.
    pub fn on_screens(&self, item: &str) -> Vec<usize> {
        let wallpaper = &self.settings.wallpaper;
        if !wallpaper.running {
            return Vec::new();
        }
        let shows = |screen: &Screen| wallpaper.on(&screen.name).item.as_deref() == Some(item);
        (0..self.screens.len()).filter(|index| shows(&self.screens[*index])).collect()
    }

    /// Adds files, projects, and everything in folders. Which ones are new, and why others are not.
    pub fn add(&mut self, files: &[impl AsRef<Path>]) -> (Vec<String>, Vec<String>) {
        let (mut new, mut problems) = (Vec::new(), Vec::new());
        for file in files.iter().map(AsRef::as_ref) {
            if !file.is_dir() || project::project_in(file).is_some() {
                self.add_one(file, &mut new).unwrap_or_else(|why| problems.push(why));
                continue;
            }
            for inside in std::fs::read_dir(file).into_iter().flatten().flatten().map(|entry| entry.path()) {
                // Other files in there are nobody's fault, but a damaged project is worth a word.
                if project::project_in(&inside).is_some() {
                    self.add_one(&inside, &mut new).unwrap_or_else(|why| problems.push(why));
                } else if inside.is_file() {
                    let _ = self.add_one(&inside, &mut new);
                }
            }
        }
        (new, problems)
    }

    fn add_one(&mut self, file: &Path, new: &mut Vec<String>) -> Result<(), String> {
        let count = self.library.items.len();
        let id = match project::project_in(file) {
            Some(project) => self.library.put(item_of(&project)?),
            None => self.library.add(file, None).ok_or_else(|| {
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                format!("“{name}” is not a video, a picture or a wallpaper project.")
            })?,
        };
        if self.library.items.len() > count {
            new.push(id);
        }
        Ok(())
    }

    /// Where the program for scenes and the helper for the Workshop keep their files.
    pub fn engine_folder(&self) -> PathBuf {
        self.home.folder().join("Engine")
    }

    /// What other programs have on this computer, and which ones.
    pub fn elsewhere(&self) -> Vec<(&'static str, Vec<PathBuf>)> {
        let found = [("Steam", self.in_steam()), ("Lite Wallpaper", self.in_lite_wallpaper())];
        found.into_iter().filter(|(_, files)| !files.is_empty()).collect()
    }

    /// The videos and pictures in the library of Lite Wallpaper that are not in this one yet.
    fn in_lite_wallpaper(&self) -> Vec<PathBuf> {
        let folder = std::env::var_os("LOCALAPPDATA").map(|folder| Path::new(&folder).join("LiteWallpaper").join("Library"));
        let files = folder.into_iter().flat_map(std::fs::read_dir).flatten().flatten().map(|entry| entry.path());
        files.filter(|file| file.is_file() && Kind::of(file).is_some() && !self.library.items.iter().any(|item| item.file == *file)).collect()
    }

    /// The projects of Wallpaper Engine that are not in the library yet.
    fn in_steam(&self) -> Vec<PathBuf> {
        let known: Vec<u64> = self.library.items.iter().filter_map(|item| item.workshop).collect();
        let number = |file: &PathBuf| file.parent()?.file_name()?.to_str()?.parse::<u64>().ok();
        let mut found = steam::projects(&self.engine_folder());
        found.retain(|file| number(file).is_none_or(|number| !known.contains(&number)));
        found
    }
}

/// What a project is in the library. A video project becomes a video like any other.
fn item_of(file: &Path) -> Result<Item, String> {
    let folder = file.parent().unwrap_or(Path::new(""));
    let name = folder.file_name().unwrap_or_default().to_string_lossy();
    let known = project::read(file).map_err(|why| format!("“{name}”: {why}"))?;
    let title = if known.title.is_empty() { name.into_owned() } else { known.title.clone() };
    let mut item = match known.kind {
        ProjectType::Scene => Item::new(&title, Kind::Scene, file),
        ProjectType::Web => Item::new(&title, Kind::Web, file),
        ProjectType::Video => {
            let video = project::contained_file(folder, &known.file).filter(|video| video.is_file());
            let video = video.ok_or_else(|| format!("“{title}”: its video is not there."))?;
            let kind = Kind::of(&video).ok_or_else(|| format!("“{title}”: this kind of video is not known."))?;
            Item::new(&title, kind, &video)
        }
        ProjectType::Unsupported => return Err(format!("“{title}” is a program. Only scenes, web pages and videos are shown.")),
    };
    item.preview = project::contained_file(folder, &known.preview).filter(|picture| picture.is_file());
    item.workshop = project::workshop_id(&known, file);
    item.tags = known.tags.into_iter().take(12).collect();
    Ok(item)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projects_become_items() {
        let folder = std::env::temp_dir().join(format!("lite-ui-project-{}", std::process::id())).join("3012345678");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("project.json");
        let made = |text: &str| {
            std::fs::write(&file, text).unwrap();
            item_of(&file)
        };
        std::fs::write(folder.join("p.jpg"), "x").unwrap();
        let scene = made(r#"{"title":"Sea <b>View</b>","type":"Scene","file":"scene.json","preview":"p.jpg","tags":["Nature"]}"#).unwrap();
        assert_eq!((scene.title.as_str(), scene.kind, scene.workshop), ("Sea View", Kind::Scene, Some(3_012_345_678)));
        assert_eq!((scene.picture(), scene.tags.len()), (folder.join("p.jpg").as_path(), 1));
        std::fs::write(folder.join("clip.mp4"), "x").unwrap();
        let video = made(r#"{"type":"video","file":"clip.mp4"}"#).unwrap();
        assert_eq!((video.title.as_str(), video.kind, video.file), ("3012345678", Kind::Video, folder.join("clip.mp4")));
        assert!(made(r#"{"title":"Gone","type":"video","file":"../../secret.mp4"}"#).unwrap_err().contains("not there"));
        assert!(made(r#"{"title":"App","type":"application","file":"run.exe"}"#).unwrap_err().contains("program"));
        assert!(made("{").unwrap_err().contains("damaged"));
        std::fs::remove_dir_all(folder.parent().unwrap()).unwrap();
    }
}
