//! Core data structures for the terminal emulator.
//!
//! The first milestone is deliberately renderer-independent: build and test
//! the screen model before connecting it to a PTY, escape-sequence parser,
//! and window/rendering backend.

pub mod terminal;

pub use terminal::{Cell, Color, Cursor, Screen, Style};
