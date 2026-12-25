//! Asks Windows what the computer is doing.
//!
//! [`Sources`] is for the widgets: loads, network, sound and the song that plays. [`machine`] knows the
//! rest: drives, temperatures, and facts about the parts. Nothing here needs a driver or more rights
//! than any program has. Only [`weather`] asks somebody on the internet, and only if the user wants it.

mod gather;
pub mod machine;
mod now;
pub mod power;
mod ring;
mod sound;
pub mod weather;
pub mod zones;

pub use gather::{octets, Loads, Needs, Sources};
pub use now::{days, first_weekday, Cover, Now, Song, Time, BANDS};
pub use ring::{Ring, PAST};
