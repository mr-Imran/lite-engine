//! Asks Windows what the computer is doing.
//!
//! [`Sources`] is for the widgets: loads, network, sound and the song that plays. [`machine`] knows the
//! rest: drives, temperatures, and facts about the parts. Nothing here needs a driver or more rights
//! than any program has.

mod gather;
pub mod machine;
mod now;
mod sound;

pub use gather::{octets, Loads, Needs, Sources};
pub use now::{days, Cover, Now, Song, Time, BANDS, PAST};
