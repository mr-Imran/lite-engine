//! Where Lite Engine keeps its files.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Home(PathBuf);

impl Home {
    /// `LiteEngine` in the folder Windows has for the data of programs on this computer. The variable
    /// `LITE_ENGINE_HOME` is for tests and for a copy on a stick.
    pub fn find() -> Option<Self> {
        let own = std::env::var_os("LITE_ENGINE_HOME").filter(|path| !path.is_empty()).map(PathBuf::from);
        let usual = || std::env::var_os("LOCALAPPDATA").map(|path| Path::new(&path).join("LiteEngine"));
        own.or_else(usual).filter(|path| path.is_absolute()).map(Self)
    }

    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    pub fn folder(&self) -> &Path {
        &self.0
    }

    /// What the user has chosen. The window writes it, the service reads it.
    pub fn settings(&self) -> PathBuf {
        self.0.join("settings.json")
    }

    pub fn library(&self) -> PathBuf {
        self.0.join("library.json")
    }

    /// What the service remembers for the next start.
    pub fn memory(&self) -> PathBuf {
        self.0.join("memory.json")
    }
}
