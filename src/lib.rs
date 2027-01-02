//! Core components for the terminal emulator and Terminal Desktop.

pub mod desktop;
pub mod terminal;

pub use desktop::{DesktopApp, DesktopWindow, TerminalDesktop, WindowManager};
pub use terminal::{
    Cell, Color, Cursor, MouseTracking, Parser, PtySession, Screen, Style, Terminal,
};
