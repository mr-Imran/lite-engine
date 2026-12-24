//! The part of Lite Engine that runs all the time: it shows the wallpaper, stops it when nobody can
//! see it, and has the icon next to the clock.

mod others;
mod plan;
mod scenes;
mod service;
mod tray;
mod turn;
mod walls;

pub use service::run;
