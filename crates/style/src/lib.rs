//! What everything that Lite Engine draws has in common: [`tokens`] for how it looks, [`motion`] for how
//! it moves, [`tone`] for calculating with colours, and [`system`] for what the user has set in Windows.
//!
//! Nothing else in the program has a duration, a curve or a corner of its own.

pub mod frames;
pub mod motion;
pub mod system;
pub mod tokens;
pub mod tone;
