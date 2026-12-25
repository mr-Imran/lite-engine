//! Clocks, meters and other things that lie between the wallpaper and the icons.
//!
//! [`draw`] paints a widget from what is known [`Now`], and does not care on what: the desktop and the
//! window of Lite Engine show the same picture. [`Stage`] has them on the desktop. It has a thread of
//! its own that sleeps until something is to be seen that was not there before.

mod draw;
mod ground;
mod life;
mod stage;

pub use draw::{draw, family, format, formats, name, size, size_of, Family, Look, GAP, KINDS, UNIT};
pub use ground::{Ground, Grounds};
pub use life::Life;
pub use lite_draw::Canvas;
pub use lite_sources::{weather, zones, Cover, Now, Song, Time};
pub use stage::{grid, place, Common, Plan, Pose, Stage};
