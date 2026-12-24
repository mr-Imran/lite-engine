//! Plays a video, a GIF or a picture on one or more windows.
//!
//! The graphics chip that drives the screen does the work: its video part decodes, and one small
//! shader scales, turns and colours, so a video never passes through main memory. One thread takes the
//! pictures from the decoder, sleeps until each is due and hands it to the compositor of Windows.

mod brush;
mod canvas;
mod clock;
mod gpu;
mod place;
mod play;
mod sound;
mod stage;
mod still;
mod video;
#[cfg(test)]
mod order;

pub use play::{Player, State, Target, Tell};
