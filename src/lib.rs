//! Core components for the terminal emulator.

pub mod terminal;

pub use terminal::{Cell, Color, Cursor, Parser, PtySession, Screen, Style, Terminal};
