//! The window of Lite Engine. It is a program of its own that only runs while it is open; the
//! wallpaper is in the hands of the service. The toolkit it is made with is there for the setup, too.

mod app;
pub mod area;
pub mod colours;
pub mod dialogs;
pub mod hash;
pub mod logo;
mod model;
mod net;
mod outline;
mod pages;
pub mod paint;
mod thumbs;
pub mod ui;
mod updates;
pub mod window;

pub use app::{run, Page};
