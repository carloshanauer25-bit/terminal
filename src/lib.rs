//! Core components for the terminal emulator.

pub mod terminal;

pub use terminal::{
    Cell, Color, Cursor, MouseTracking, Parser, PtySession, Screen, Style, Terminal,
};
