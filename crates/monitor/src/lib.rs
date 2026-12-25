//! How busy the computer is: small numbers on the taskbar, and a panel that opens from them.
//!
//! The numbers have a thread of their own. It wakes up once in a second, asks Windows, and paints only
//! if a digit has changed. The panel is a program of its own that is only there while it is open, so
//! closing it gives back everything it needed.

mod feed;
mod letter;
mod page;
mod panel;
mod readout;
mod strip;

pub use feed::{Feed, Known};
pub use panel::show;
pub use strip::{Monitor, Plan, Start, LOAD};
