//! Wallpapers that were made with Wallpaper Engine.
//!
//! Scenes and web pages are drawn by [we-layerd](https://github.com/Aromatic05/we-layerd), another
//! program with its own licence, see the folder `engine`. This crate reads the projects, keeps that
//! program running while it is needed, and talks to its helper for the Steam Workshop.

pub mod engine;
pub mod project;
pub mod steam;
pub mod workshop;

use serde_json::Value;

/// Short ways to the parts of a JSON value. What is missing or of another kind is empty.
pub(crate) trait Parts {
    fn text(&self, key: &str) -> &str;
    fn number(&self, key: &str) -> f64;
    fn flag(&self, key: &str) -> Option<bool>;
    fn list(&self, key: &str) -> &[Value];
}

impl Parts for Value {
    fn text(&self, key: &str) -> &str {
        self.get(key).and_then(Value::as_str).unwrap_or("")
    }

    fn number(&self, key: &str) -> f64 {
        self.get(key).and_then(Value::as_f64).unwrap_or(0.0)
    }

    fn flag(&self, key: &str) -> Option<bool> {
        self.get(key).and_then(Value::as_bool)
    }

    fn list(&self, key: &str) -> &[Value] {
        self.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
    }
}
