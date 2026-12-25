use std::collections::VecDeque;

/// A terminal color. Indexed and RGB colors are represented without
/// constraining the renderer to a particular color-management implementation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Color {
    #[default]
    Default,
    Indexed(u8),
    Rgb { r: u8, g: u8, b: u8 },
}

/// Text styling attached to a screen cell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub foreground: Color,
    pub background: Color,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub inverse: bool,
}

/// One stored character and its style.
///
/// This initial model stores one Rust `char` per cell. Full grapheme-cluster
/// and double-width handling is a separate milestone; do not treat this as
/// complete Unicode terminal layout yet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    pub character: char,
    pub style: Style,
}

impl Cell {
    pub fn blank() -> Self {
        Self {
            character: ' ',
            style: Style::default(),
        }
    }
}

/// Zero-based cursor position in the visible screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cursor {
    pub column: usize,
    pub row: usize,
}

/// A fixed-size visible terminal screen with bounded scrollback.
#[derive(Clone, Debug)]
pub struct Screen {
    width: usize,
    height: usize,
    rows: Vec<Vec<Cell>>,
    scrollback: VecDeque<Vec<Cell>>,
    scrollback_limit: usize,
    cursor: Cursor,
    current_style: Style,
    wrap_pending: bool,
}

impl Screen {
    pub fn new(width: usize, height: usize, scrollback_limit: usize) -> Self {
        assert!(width > 0, "screen width must be non-zero");
        assert!(height > 0, "screen height must be non-zero");

        Self {
            width,
            height,
            rows: vec![vec![Cell::blank(); width]; height],
            scrollback: VecDeque::new(),
            scrollback_limit,
            cursor: Cursor::default(),
            current_style: Style::default(),
            wrap_pending: false,
        }
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn cursor(&self) -> Cursor {
        self.cursor
    }

    pub fn scrollback_len(&self) -> usize {
        self.scrollback.len()
    }

    pub fn row(&self, row: usize) -> Option<&[Cell]> {
        self.rows.get(row).map(Vec::as_slice)
    }

    pub fn scrollback_row(&self, row: usize) -> Option<&[Cell]> {
        self.scrollback.get(row).map(Vec::as_slice)
    }

    pub fn set_style(&mut self, style: Style) {
        self.current_style = style;
    }

    /// Write printable characters and the basic line-control characters
    /// handled by the screen model. Escape sequences are parsed in a later
    /// milestone by the dedicated VT parser.
    pub fn write_text(&mut self, text: &str) {
        for character in text.chars() {
            match character {
                '\n' => self.line_feed(),
                '\r' => {
                    self.cursor.column = 0;
                    self.wrap_pending = false;
                }
                '\u{0008}' => {
                    self.cursor.column = self.cursor.column.saturating_sub(1);
                    self.wrap_pending = false;
                }
                '\t' => {
                    let next_tab = ((self.cursor.column / 8) + 1) * 8;
                    let spaces = next_tab.saturating_sub(self.cursor.column).max(1);
                    for _ in 0..spaces {
                        self.put_character(' ');
                    }
                }
                character if !character.is_control() => self.put_character(character),
                _ => {}
            }
        }
    }

    pub fn clear(&mut self) {
        self.rows = vec![vec![Cell::blank(); self.width]; self.height];
        self.cursor = Cursor::default();
        self.wrap_pending = false;
    }

    /// Resize the visible grid, preserving the top-left portion of existing
    /// rows and clamping the cursor to the new dimensions.
    pub fn resize(&mut self, width: usize, height: usize) {
        assert!(width > 0, "screen width must be non-zero");
        assert!(height > 0, "screen height must be non-zero");

        self.width = width;
        self.height = height;
        self.rows.resize_with(height, || vec![Cell::blank(); width]);

        for row in &mut self.rows {
            row.resize(width, Cell::blank());
        }

        self.cursor.column = self.cursor.column.min(width - 1);
        self.cursor.row = self.cursor.row.min(height - 1);
        self.wrap_pending = false;
    }

    fn put_character(&mut self, character: char) {
        if self.wrap_pending {
            self.cursor.column = 0;
            self.line_feed();
        }

        self.rows[self.cursor.row][self.cursor.column] = Cell {
            character,
            style: self.current_style,
        };

        if self.cursor.column + 1 == self.width {
            self.wrap_pending = true;
        } else {
            self.cursor.column += 1;
        }
    }

    fn line_feed(&mut self) {
        self.wrap_pending = false;

        if self.cursor.row + 1 < self.height {
            self.cursor.row += 1;
            return;
        }

        let removed = self.rows.remove(0);
        if self.scrollback_limit > 0 {
            self.scrollback.push_back(removed);
            while self.scrollback.len() > self.scrollback_limit {
                self.scrollback.pop_front();
            }
        }

        self.rows.push(vec![Cell::blank(); self.width]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(screen: &Screen, row: usize) -> String {
        screen
            .row(row)
            .unwrap()
            .iter()
            .map(|cell| cell.character)
            .collect()
    }

    #[test]
    fn writes_text_and_tracks_cursor() {
        let mut screen = Screen::new(8, 2, 10);
        screen.write_text("hello");

        assert_eq!(&line(&screen, 0)[..5], "hello");
        assert_eq!(screen.cursor(), Cursor { column: 5, row: 0 });
    }

    #[test]
    fn wraps_only_when_next_character_arrives() {
        let mut screen = Screen::new(4, 2, 10);
        screen.write_text("abcd");

        assert_eq!(screen.cursor(), Cursor { column: 3, row: 0 });
        screen.write_text("e");

        assert_eq!(line(&screen, 0), "abcd");
        assert_eq!(&line(&screen, 1)[..1], "e");
    }

    #[test]
    fn line_feed_scrolls_into_bounded_scrollback() {
        let mut screen = Screen::new(4, 2, 1);
        screen.write_text("one\ntwo\nthree");

        assert_eq!(screen.scrollback_len(), 1);
        assert_eq!(screen.scrollback_row(0).unwrap().iter().map(|c| c.character).collect::<String>(), "one ");
        assert_eq!(line(&screen, 0), "two ");
        assert_eq!(&line(&screen, 1)[..5.min(screen.width())], "thre");
    }

    #[test]
    fn carriage_return_overwrites_from_column_zero() {
        let mut screen = Screen::new(6, 1, 0);
        screen.write_text("abcdef\rXY");

        assert_eq!(&line(&screen, 0)[..6], "XYcdef");
    }

    #[test]
    fn resize_preserves_existing_content_and_clamps_cursor() {
        let mut screen = Screen::new(6, 2, 10);
        screen.write_text("abcdef");
        screen.resize(3, 1);

        assert_eq!(screen.width(), 3);
        assert_eq!(screen.height(), 1);
        assert_eq!(line(&screen, 0), "abc");
        assert_eq!(screen.cursor(), Cursor { column: 2, row: 0 });
    }

    #[test]
    fn style_is_copied_to_written_cells() {
        let mut screen = Screen::new(4, 1, 0);
        let style = Style {
            foreground: Color::Rgb { r: 20, g: 40, b: 60 },
            bold: true,
            ..Style::default()
        };
        screen.set_style(style);
        screen.write_text("x");

        assert_eq!(screen.row(0).unwrap()[0].style, style);
    }
}
