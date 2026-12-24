//! Files that are never half written, and that lose as little as possible when they are damaged.

use serde::{de::DeserializeOwned, Serialize};
use serde_json::{Map, Value};
use std::io::{self, Write};
use std::path::Path;

/// A JSON file with named groups that are read one by one.
#[derive(Debug, Default)]
pub struct Sections {
    groups: Map<String, Value>,
    /// Groups that were there but made no sense.
    pub lost: Vec<String>,
}

impl Sections {
    pub fn parse(text: &str) -> Option<Self> {
        let groups = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
        Some(Self { groups, lost: Vec::new() })
    }

    /// The file at `path`. One that is not JSON at all is set aside, not overwritten.
    pub fn load(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        Self::parse(&text).unwrap_or_else(|| {
            let _ = std::fs::rename(path, path.with_extension("damaged.json"));
            Self { lost: vec!["everything".into()], ..Self::default() }
        })
    }

    pub fn take<T: DeserializeOwned + Default>(&mut self, name: &str) -> T {
        let Some(value) = self.groups.get(name) else {
            return T::default();
        };
        T::deserialize(value).unwrap_or_else(|_| {
            self.lost.push(name.into());
            T::default()
        })
    }

    /// Replaces one group. Groups that this version does not know stay in the file.
    pub fn put(&mut self, name: &str, value: &impl Serialize) {
        if let Ok(value) = serde_json::to_value(value) {
            self.groups.insert(name.into(), value);
        }
    }

    pub fn text(&self) -> String {
        serde_json::to_string_pretty(&self.groups).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        replace(path, self.text().as_bytes())
    }
}

/// Writes next to the file first and then changes places, so that a crash or a power cut leaves
/// either the old or the new content.
pub fn replace(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let beside = path.with_extension(format!("{}.new", std::process::id()));
    let written = std::fs::File::create(&beside).and_then(|mut file| {
        file.write_all(content)?;
        file.sync_all()
    });
    written.and_then(|()| std::fs::rename(&beside, path)).inspect_err(|_| {
        let _ = std::fs::remove_file(&beside);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("lite-core-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn a_file_is_replaced_whole_and_leaves_nothing_beside_it() {
        let folder = folder("replace");
        let file = folder.join("deep").join("settings.json");
        replace(&file, b"one").unwrap();
        replace(&file, b"two").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_damaged_file_is_kept_aside() {
        let folder = folder("damaged");
        let file = folder.join("settings.json");
        replace(&file, b"{ \"look\": ").unwrap();
        assert_eq!(Sections::load(&file).lost, ["everything"]);
        assert!(!file.exists() && folder.join("settings.damaged.json").exists());
        assert!(Sections::load(&file).lost.is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn groups_of_a_newer_version_are_not_thrown_away() {
        let mut sections = Sections::parse("\u{feff}{\"holograms\":{\"on\":true}}").unwrap();
        sections.put("volume", &5);
        assert!(sections.text().contains("holograms"));
        assert_eq!(sections.take::<u8>("volume"), 5);
    }
}
