//! Thin integration adapter around Rio's embeddable VT engine.
//!
//! This keeps the upstream terminal model independent from our PTY and GPU
//! renderer. The production Terminal wrapper can migrate to this engine
//! without changing the renderer-facing API all at once.

use rio_vt::ansi::CursorShape;
use rio_vt::crosswords::{Crosswords, CrosswordsSize};
use rio_vt::crosswords::pos::Column;
use rio_vt::event::{VoidListener, WindowId};
use rio_vt::performer::handler::Processor;

/// A headless Rio-VT terminal core, ready to be paired with our PTY and renderer.
pub struct RioCore {
    terminal: Crosswords<VoidListener>,
    parser: Processor,
}

impl RioCore {
    /// Create a terminal grid with the requested dimensions and scrollback.
    pub fn new(columns: usize, rows: usize, scrollback_limit: usize) -> Self {
        let size = CrosswordsSize::new(columns.max(2), rows.max(1));
        Self {
            terminal: Crosswords::new(
                size,
                CursorShape::Block,
                VoidListener,
                WindowId::from(0),
                0,
                scrollback_limit,
            ),
            parser: Processor::default(),
        }
    }

    /// Feed bytes from a PTY into Rio's VT parser.
    pub fn advance(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.terminal, bytes);
    }

    /// Resize the terminal grid, preserving Rio's reflow and history behavior.
    pub fn resize(&mut self, columns: usize, rows: usize) {
        self.terminal
            .resize(CrosswordsSize::new(columns.max(2), rows.max(1)));
    }

    pub fn columns(&self) -> usize {
        self.terminal.columns()
    }

    pub fn rows(&self) -> usize {
        self.terminal.screen_lines()
    }

    pub fn scrollback_offset(&self) -> usize {
        self.terminal.display_offset()
    }

    pub fn cursor(&self) -> (usize, usize) {
        let cursor = self.terminal.cursor();
        (cursor.pos.col.0, cursor.pos.row.0.max(0) as usize)
    }

    pub fn cursor_visible(&self) -> bool {
        self.terminal.cursor().is_visible()
    }

    /// Extract visible text for tests, diagnostics, or a simple renderer.
    pub fn visible_text(&self) -> Vec<String> {
        let rows = self.terminal.visible_rows();
        rows.iter()
            .map(|row| {
                (0..self.columns())
                    .map(|column| row[Column(column)].c())
                    .collect()
            })
            .collect()
    }

    pub fn selected_text(&self) -> Option<String> {
        self.terminal.selection_to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rio_core_parses_text_and_sgr_colors() {
        let mut core = RioCore::new(20, 2, 100);
        core.advance(b"\x1b[31mhello\x1b[0m world");

        assert!(core.visible_text()[0].starts_with("hello world"));
        assert_eq!(core.cursor(), (11, 0));
    }

    #[test]
    fn rio_core_resizes_and_retains_terminal_content() {
        let mut core = RioCore::new(20, 2, 100);
        core.advance(b"hello");
        core.resize(30, 3);

        assert_eq!(core.columns(), 30);
        assert_eq!(core.rows(), 3);
        assert!(core.visible_text()[0].starts_with("hello"));
    }
}
