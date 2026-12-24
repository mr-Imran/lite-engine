//! The taskbar of Windows: how it looks, how its parts are arranged, and a dock that takes the place
//! of its buttons.
//!
//! Nothing of Windows is replaced or changed for good. Parts are hidden or moved and carry a mark, so
//! that they can be put back at any time, also by another run after this one was killed.

mod accent;
mod bars;
pub mod dock;
mod layout;
pub mod options;
mod owner;
mod shape;
mod start_place;
mod surface;
mod win;

pub use owner::Owner;
pub use win::is_windows_11;
