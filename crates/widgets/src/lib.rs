//! Clocks, meters and other things that lie between the wallpaper and the icons.
//!
//! [`draw`] paints a widget from what is known [`Now`], and does not care on what: the desktop and the
//! window of Lite Engine show the same picture. [`Stage`] has them on the desktop. It has a thread of
//! its own that sleeps until something is to be seen that was not there before.

mod canvas;
mod draw;
mod gather;
mod now;
mod sound;
mod stage;

pub use canvas::Canvas;
pub use draw::{draw, name, size, uses_text, KINDS};
pub use now::{Cover, Now, Song, Time};
pub use stage::{Plan, Pose, Stage};
