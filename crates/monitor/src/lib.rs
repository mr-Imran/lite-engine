//! How busy the computer is: small numbers on the taskbar, and a panel that opens from them.
//!
//! The numbers have a thread of their own. It wakes up once in a second, asks Windows, and paints only
//! if a digit has changed. The panel has another one that is only there while the panel is open, so
//! that closing it gives back everything it needed.

mod feed;
mod page;
mod panel;
mod readout;
mod strip;

pub use feed::{Feed, Known};
pub use strip::{Ask, Monitor, Plan};
