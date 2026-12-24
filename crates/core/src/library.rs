//! The wallpapers the user has collected.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Video,
    /// Moving pictures without sound, such as GIFs.
    Animation,
    Picture,
    /// Made with Wallpaper Engine. The file is a `project.json`.
    Scene,
    Web,
}

impl Kind {
    /// What a file is, by its name. Projects of Wallpaper Engine have to be read to know that.
    pub fn of(file: &Path) -> Option<Self> {
        let ending = file.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ending.as_str() {
            "mp4" | "m4v" | "mov" | "mkv" | "webm" | "avi" | "wmv" => Self::Video,
            "gif" => Self::Animation,
            "jpg" | "jpeg" | "png" | "bmp" | "webp" | "tif" | "tiff" | "heic" | "avif" | "jxl" => Self::Picture,
            _ => return None,
        })
    }

    /// Drawn by the program for scenes, not by our own player.
    pub fn needs_engine(self) -> bool {
        matches!(self, Self::Scene | Self::Web)
    }

    pub fn moves(self) -> bool {
        self != Self::Picture
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub kind: Kind,
    pub file: PathBuf,
    #[serde(default)]
    pub favourite: bool,
    /// A smaller copy that was made for this computer.
    #[serde(default)]
    pub copy: Option<PathBuf>,
    /// The user wants the original even though there is a copy. Stays until they say otherwise.
    #[serde(default)]
    pub keep_original: bool,
    /// A picture of it, if it brings one along.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Its number in the Steam Workshop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workshop: Option<u64>,
    /// What the user has changed about a scene or a page.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, Value>,
}

impl Item {
    /// Not in a library yet, so it has no id.
    pub fn new(title: &str, kind: Kind, file: &Path) -> Self {
        Self {
            id: String::new(),
            title: title.trim().into(),
            kind,
            file: file.into(),
            favourite: false,
            copy: None,
            keep_original: false,
            preview: None,
            tags: Vec::new(),
            workshop: None,
            values: BTreeMap::new(),
        }
    }

    /// The file to make a small picture of.
    pub fn picture(&self) -> &Path {
        self.preview.as_deref().unwrap_or(&self.file)
    }

    /// The file to play.
    pub fn plays(&self) -> &Path {
        self.copy.as_deref().filter(|_| !self.keep_original).unwrap_or(&self.file)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub items: Vec<Item>,
    last: u64,
}

/// Windows does not care about capitals in names, nor about the direction of slashes.
fn same(one: &Path, other: &Path) -> bool {
    let plain = |path: &Path| path.to_string_lossy().replace('/', "\\").to_lowercase();
    plain(one) == plain(other)
}

impl Library {
    pub fn find(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|item| item.id == id)
    }

    /// Adds a file and gives its id, or the id it has already. `None` if it is no wallpaper.
    pub fn add(&mut self, file: &Path, title: Option<&str>) -> Option<String> {
        let kind = Kind::of(file)?;
        let named = || file.file_stem().map(|name| name.to_string_lossy().replace(['_', '.'], " "));
        let title = title.map(str::to_owned).or_else(named)?;
        Some(self.put(Item::new(&title, kind, file)))
    }

    /// Adds an item and gives its id, or the one it has if the file is there already.
    pub fn put(&mut self, mut item: Item) -> String {
        if let Some(known) = self.items.iter().find(|known| same(&known.file, &item.file)) {
            return known.id.clone();
        }
        self.last += 1;
        item.id = format!("w{}", self.last);
        self.items.push(item);
        format!("w{}", self.last)
    }

    pub fn remove(&mut self, id: &str) -> Option<Item> {
        let index = self.items.iter().position(|item| item.id == id)?;
        Some(self.items.remove(index))
    }

    /// Points an item to where its file is now. Its name, its place and every choice stay.
    pub fn relink(&mut self, id: &str, file: &Path) -> bool {
        let taken = self.items.iter().any(|item| item.id != id && same(&item.file, file));
        let (Some(kind), Some(item)) = (Kind::of(file), self.items.iter_mut().find(|item| item.id == id)) else {
            return false;
        };
        if !taken {
            (item.kind, item.file, item.copy) = (kind, file.into(), None);
        }
        !taken
    }

    /// Forgets a copy that is gone, so that the original plays again.
    pub fn copy_removed(&mut self, copy: &Path) {
        for item in &mut self.items {
            item.copy.take_if(|known| same(known, copy));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_in_the_library_once() {
        let mut library = Library::default();
        let id = library.add(Path::new(r"C:\Videos\Night_City.MP4"), None).unwrap();
        assert_eq!(library.add(Path::new("c:/videos/night_city.mp4"), None), Some(id.clone()));
        assert_eq!(library.add(Path::new(r"C:\Videos\notes.txt"), None), None);
        let item = library.find(&id).unwrap();
        assert_eq!((item.title.as_str(), item.kind, library.items.len()), ("Night City", Kind::Video, 1));
    }

    #[test]
    fn an_id_is_never_used_again() {
        let mut library = Library::default();
        let first = library.add(Path::new("a.gif"), None).unwrap();
        library.remove(&first).unwrap();
        assert_ne!(library.add(Path::new("b.gif"), None).unwrap(), first);
        assert!(library.remove(&first).is_none());
    }

    #[test]
    fn the_original_stays_chosen() {
        let mut library = Library::default();
        let id = library.add(Path::new("a.mp4"), Some("Mine")).unwrap();
        library.items[0].copy = Some("a-small.mp4".into());
        assert_eq!(library.find(&id).unwrap().plays(), Path::new("a-small.mp4"));
        library.items[0].keep_original = true;
        let text = serde_json::to_string(&library).unwrap();
        let mut library: Library = serde_json::from_str(&text).unwrap();
        assert_eq!(library.find(&id).unwrap().plays(), Path::new("a.mp4"));
        library.items[0].keep_original = false;
        library.copy_removed(Path::new("A-small.mp4"));
        assert_eq!(library.find(&id).unwrap().plays(), Path::new("a.mp4"));
    }

    #[test]
    fn a_moved_file_keeps_its_item() {
        let mut library = Library::default();
        let (one, _) = (library.add(Path::new("a.mp4"), None).unwrap(), library.add(Path::new("b.mp4"), None));
        library.items[0].favourite = true;
        assert!(!library.relink(&one, Path::new("B.mp4")), "belongs to another item");
        assert!(!library.relink(&one, Path::new("a.txt")));
        assert!(library.relink(&one, Path::new("new/a.webm")) && library.items[0].favourite);
    }
}
