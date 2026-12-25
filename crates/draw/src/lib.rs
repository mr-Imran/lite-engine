//! Shapes, words and graphs for Direct2D, on whatever it draws: a window, a picture in memory, or the
//! desktop.
//!
//! What is drawn again and again is kept: words that are laid out already, colours that change along the
//! way, and graphs. So a frame that shows nothing new takes nothing from memory either.

mod canvas;
mod curve;
mod letters;
pub mod sign;
mod short;

pub use canvas::{around, Canvas, Point, Spot};
pub use curve::Graph;
pub use letters::{left, middle, right, Side, Type};
pub use short::Short;
