//! The sound of Euterpe: projects, instruments, effects and playback. It knows nothing about windows.

pub mod demo;
mod dsp;
mod engine;
pub mod file;
mod model;
mod output;
mod presets;
mod voice;

pub use dsp::Frame;
pub use engine::{Meters, Msg, Range, render};
pub use model::*;
pub use output::Studio;
pub use presets::{GROUPS, Preset, preset, presets, starter};
pub use voice::Shelf;
