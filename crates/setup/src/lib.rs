//! Installs, updates and removes Lite Engine. It is for one user, needs no administrator, and what
//! it does can be read in `place`: files in one folder, one entry in the list of programs, and links.

pub mod bundle;
mod place;
mod running;
mod window;

pub use window::{remove, setup, Way};
