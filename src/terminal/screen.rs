use std::collections::VecDeque;

use unicode_width::UnicodeWidthChar;

/// A terminal color independent of any rendering backend.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Color {
    #[default]
    Default,
    Indexed(u8),
    Rgb {
        r: u8,
        g: u8,
        b: u8,
    },
}

/// Text attributes stored with each cell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub foreground: Color,
    pub background: Color,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub inverse: bool,
}

/// One character and its style.
///
/// A cell stores one Unicode scalar. Double-width glyphs use a continuation
/// cell; combining marks and grapheme-cluster shaping remain incomplete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub character: char,
    pub style: Style,
    /// 0 marks a wide-character continuation cell; normal cells are 1 or 2.
    pub width: u8,
}

impl Cell {
    pub fn blank() -> Self {
        Self {
            character: ' ',
            style: Style::default(),
            width: 1,
        }
    }
}

impl Default for Cell {
    fn default() -> Self {
        Self::blank()
    }
}

/// Zero-based cursor position in the visible screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cursor {
    pub column: usize,
    pub row: usize,
}

#[derive(Clone, Debug)]
struct ScreenBuffer {
    rows: Vec<Vec<Cell>>,
    scrollback: VecDeque<Vec<Cell>>,
    cursor: Cursor,
    current_style: Style,
    wrap_pending: bool,
    scroll_top: usize,
    scroll_bottom: usize,
}

/// Mouse tracking modes requested by full-screen terminal applications.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MouseTracking {
    #[default]
    Disabled,
    Press,
    ButtonMotion,
    AnyMotion,
}

/// A fixed-size visible screen with bounded scrollback.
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
    scroll_top: usize,
    scroll_bottom: usize,
    primary: Option<ScreenBuffer>,
    cursor_visible: bool,
    mouse_tracking: MouseTracking,
    sgr_mouse: bool,
    focus_reporting: bool,
    scrollback_offset: usize,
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
            scroll_top: 0,
            scroll_bottom: height - 1,
            primary: None,
            cursor_visible: true,
            mouse_tracking: MouseTracking::Disabled,
            sgr_mouse: false,
            focus_reporting: false,
            scrollback_offset: 0,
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

    pub fn style(&self) -> Style {
        self.current_style
    }

    pub fn cursor_visible(&self) -> bool {
        self.cursor_visible
    }

    pub fn mouse_tracking(&self) -> MouseTracking {
        self.mouse_tracking
    }

    pub fn set_mouse_tracking(&mut self, mode: MouseTracking) {
        self.mouse_tracking = mode;
    }

    pub fn clear_mouse_tracking(&mut self, mode: MouseTracking) {
        if self.mouse_tracking == mode {
            self.mouse_tracking = MouseTracking::Disabled;
        }
    }

    pub fn sgr_mouse(&self) -> bool {
        self.sgr_mouse
    }

    pub fn set_sgr_mouse(&mut self, enabled: bool) {
        self.sgr_mouse = enabled;
    }

    pub fn focus_reporting(&self) -> bool {
        self.focus_reporting
    }

    pub fn set_focus_reporting(&mut self, enabled: bool) {
        self.focus_reporting = enabled;
    }

    /// Scroll the user's viewport through primary-screen history. Positive
    /// values move upward into history; negative values return toward live output.
    pub fn scroll_view_by(&mut self, amount: isize) -> bool {
        if self.primary.is_some() || amount == 0 {
            return false;
        }
        let previous = self.scrollback_offset;
        if amount > 0 {
            self.scrollback_offset = self
                .scrollback_offset
                .saturating_add(amount as usize)
                .min(self.scrollback.len());
        } else {
            self.scrollback_offset = self.scrollback_offset.saturating_sub(amount.unsigned_abs());
        }
        previous != self.scrollback_offset
    }

    pub fn scrollback_offset(&self) -> usize {
        self.scrollback_offset
    }

    /// Row used for presentation, including the scrollback viewport.
    pub fn display_row(&self, row: usize) -> Option<&[Cell]> {
        if row >= self.height {
            return None;
        }
        if self.scrollback_offset == 0 {
            return self.row(row);
        }
        let total_rows = self.scrollback.len() + self.height;
        let first_visible = total_rows.saturating_sub(self.height + self.scrollback_offset);
        let index = first_visible + row;
        if index < self.scrollback.len() {
            self.scrollback_row(index)
        } else {
            self.row(index - self.scrollback.len())
        }
    }

    pub fn set_cursor_visible(&mut self, visible: bool) {
        self.cursor_visible = visible;
    }

    pub fn is_alternate_screen(&self) -> bool {
        self.primary.is_some()
    }

    /// Switch to a clean alternate buffer while preserving the primary screen.
    pub fn enter_alternate_screen(&mut self) {
        if self.primary.is_some() {
            return;
        }
        self.scrollback_offset = 0;

        let primary = ScreenBuffer {
            rows: std::mem::replace(
                &mut self.rows,
                vec![vec![Cell::blank(); self.width]; self.height],
            ),
            scrollback: std::mem::take(&mut self.scrollback),
            cursor: std::mem::take(&mut self.cursor),
            current_style: std::mem::take(&mut self.current_style),
            wrap_pending: std::mem::take(&mut self.wrap_pending),
            scroll_top: std::mem::replace(&mut self.scroll_top, 0),
            scroll_bottom: std::mem::replace(&mut self.scroll_bottom, self.height - 1),
        };
        self.primary = Some(primary);
    }

    /// Restore the primary buffer after leaving the alternate screen.
    pub fn leave_alternate_screen(&mut self) {
        let Some(primary) = self.primary.take() else {
            return;
        };
        self.rows = primary.rows;
        self.scrollback = primary.scrollback;
        self.cursor = primary.cursor;
        self.current_style = primary.current_style;
        self.wrap_pending = primary.wrap_pending;
        self.scroll_top = primary.scroll_top;
        self.scroll_bottom = primary.scroll_bottom;
    }

    /// Set the inclusive scrolling region using zero-based row positions.
    pub fn set_scroll_region(&mut self, top: usize, bottom: usize) -> bool {
        if top >= bottom || bottom >= self.height {
            return false;
        }
        self.scroll_top = top;
        self.scroll_bottom = bottom;
        self.set_cursor_position(0, top);
        true
    }

    pub fn scroll_region_up(&mut self, count: usize) {
        let record_scrollback = self.scroll_top == 0 && self.scroll_bottom + 1 == self.height;
        for _ in 0..count.min(self.scroll_bottom - self.scroll_top + 1) {
            let removed = self.rows.remove(self.scroll_top);
            if record_scrollback && self.scrollback_limit > 0 {
                self.scrollback.push_back(removed);
                while self.scrollback.len() > self.scrollback_limit {
                    self.scrollback.pop_front();
                }
            }
            self.rows
                .insert(self.scroll_bottom, vec![Cell::blank(); self.width]);
        }
        self.wrap_pending = false;
    }

    pub fn scroll_region_down(&mut self, count: usize) {
        for _ in 0..count.min(self.scroll_bottom - self.scroll_top + 1) {
            self.rows.remove(self.scroll_bottom);
            self.rows
                .insert(self.scroll_top, vec![Cell::blank(); self.width]);
        }
        self.wrap_pending = false;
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

    pub fn reset_style(&mut self) {
        self.current_style = Style::default();
    }

    pub fn set_cursor_position(&mut self, column: usize, row: usize) {
        self.cursor.column = column.min(self.width - 1);
        self.cursor.row = row.min(self.height - 1);
        self.wrap_pending = false;
    }

    pub fn move_cursor_up(&mut self, count: usize) {
        self.cursor.row = self.cursor.row.saturating_sub(count);
        self.wrap_pending = false;
    }

    pub fn move_cursor_down(&mut self, count: usize) {
        self.cursor.row = self.cursor.row.saturating_add(count).min(self.height - 1);
        self.wrap_pending = false;
    }

    pub fn move_cursor_forward(&mut self, count: usize) {
        self.cursor.column = self.cursor.column.saturating_add(count).min(self.width - 1);
        self.wrap_pending = false;
    }

    pub fn move_cursor_back(&mut self, count: usize) {
        self.cursor.column = self.cursor.column.saturating_sub(count);
        self.wrap_pending = false;
    }

    pub fn carriage_return(&mut self) {
        self.cursor.column = 0;
        self.wrap_pending = false;
    }

    pub fn line_feed(&mut self) {
        self.wrap_pending = false;
        if self.cursor.row == self.scroll_bottom {
            self.scroll_region_up(1);
        } else if self.cursor.row + 1 < self.height {
            self.cursor.row += 1;
        } else {
            self.scroll_up(1);
        }
    }

    pub fn reverse_index(&mut self) {
        self.wrap_pending = false;
        if self.cursor.row == self.scroll_top {
            self.scroll_region_down(1);
        } else if self.cursor.row > 0 {
            self.cursor.row -= 1;
        } else {
            self.scroll_down(1);
        }
    }

    pub fn scroll_up(&mut self, count: usize) {
        let top = self.scroll_top;
        let bottom = self.scroll_bottom;
        self.scroll_top = 0;
        self.scroll_bottom = self.height - 1;
        self.scroll_region_up(count);
        self.scroll_top = top;
        self.scroll_bottom = bottom;
    }

    pub fn scroll_down(&mut self, count: usize) {
        let top = self.scroll_top;
        let bottom = self.scroll_bottom;
        self.scroll_top = 0;
        self.scroll_bottom = self.height - 1;
        self.scroll_region_down(count);
        self.scroll_top = top;
        self.scroll_bottom = bottom;
    }

    pub fn erase_in_line(&mut self, mode: u16) {
        let (start, end) = match mode {
            1 => (0, self.cursor.column + 1),
            2 => (0, self.width),
            _ => (self.cursor.column, self.width),
        };
        self.erase_cells(self.cursor.row, start, end);
    }

    fn erase_cells(&mut self, row: usize, start: usize, end: usize) {
        let mut start = start.min(self.width);
        let mut end = end.min(self.width);
        if start < self.width && self.rows[row][start].width == 0 && start > 0 {
            start -= 1;
        }
        if end > 0 && end < self.width && self.rows[row][end - 1].width == 2 {
            end += 1;
        }
        self.rows[row][start..end].fill(Cell::blank());
    }

    pub fn erase_in_display(&mut self, mode: u16) {
        match mode {
            1 => {
                for row in &mut self.rows[..self.cursor.row] {
                    row.fill(Cell::blank());
                }
                self.erase_in_line(1);
            }
            2 => {
                for row in &mut self.rows {
                    row.fill(Cell::blank());
                }
                self.scrollback_offset = 0;
            }
            3 => {
                self.scrollback.clear();
                self.scrollback_offset = 0;
            }
            _ => {
                self.erase_in_line(0);
                for row in &mut self.rows[self.cursor.row + 1..] {
                    row.fill(Cell::blank());
                }
            }
        }
    }

    /// Write printable characters and basic control characters.
    pub fn write_text(&mut self, text: &str) {
        for character in text.chars() {
            match character {
                '\n' => self.line_feed(),
                '\r' => self.carriage_return(),
                '\u{0008}' => self.move_cursor_back(1),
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
        for row in &mut self.rows {
            row.fill(Cell::blank());
        }
        self.cursor = Cursor::default();
        self.wrap_pending = false;
        self.reset_style();
    }

    /// Reset both screen buffers and terminal-local display state.
    pub fn reset(&mut self) {
        self.leave_alternate_screen();
        self.clear();
        self.scrollback.clear();
        self.scrollback_offset = 0;
        self.scroll_top = 0;
        self.scroll_bottom = self.height - 1;
        self.cursor_visible = true;
        self.mouse_tracking = MouseTracking::Disabled;
        self.sgr_mouse = false;
        self.focus_reporting = false;
        self.scrollback_offset = 0;
    }

    /// Resize while preserving the top-left portion of existing content.
    pub fn resize(&mut self, width: usize, height: usize) {
        assert!(width > 0, "screen width must be non-zero");
        assert!(height > 0, "screen height must be non-zero");
        self.width = width;
        self.height = height;
        resize_rows(&mut self.rows, width, height);
        resize_scrollback(&mut self.scrollback, width);
        self.scrollback_offset = self.scrollback_offset.min(self.scrollback.len());
        self.cursor.column = self.cursor.column.min(width - 1);
        self.cursor.row = self.cursor.row.min(height - 1);
        clamp_scroll_region(&mut self.scroll_top, &mut self.scroll_bottom, height);
        self.wrap_pending = false;

        if let Some(primary) = &mut self.primary {
            resize_rows(&mut primary.rows, width, height);
            resize_scrollback(&mut primary.scrollback, width);
            primary.cursor.column = primary.cursor.column.min(width - 1);
            primary.cursor.row = primary.cursor.row.min(height - 1);
            clamp_scroll_region(&mut primary.scroll_top, &mut primary.scroll_bottom, height);
            primary.wrap_pending = false;
        }
    }

    fn put_character(&mut self, character: char) {
        let cell_width = UnicodeWidthChar::width(character).unwrap_or(1).min(2);
        if cell_width == 0 {
            return;
        }
        let cell_width = if cell_width > self.width {
            1
        } else {
            cell_width
        };

        if self.wrap_pending || self.cursor.column + cell_width > self.width {
            self.cursor.column = 0;
            self.line_feed();
        }

        let row = self.cursor.row;
        let column = self.cursor.column;
        self.clear_cell(row, column);
        if cell_width == 2 {
            self.clear_cell(row, column + 1);
        }

        self.rows[row][column] = Cell {
            character,
            style: self.current_style,
            width: cell_width as u8,
        };
        if cell_width == 2 {
            self.rows[row][column + 1] = Cell {
                character: ' ',
                style: self.current_style,
                width: 0,
            };
        }

        let next_column = column + cell_width;
        if next_column >= self.width {
            self.cursor.column = self.width - 1;
            self.wrap_pending = true;
        } else {
            self.cursor.column = next_column;
        }
    }

    fn clear_cell(&mut self, row: usize, column: usize) {
        let cell = self.rows[row][column];
        if cell.width == 0 && column > 0 {
            self.rows[row][column - 1] = Cell::blank();
        } else if cell.width == 2 && column + 1 < self.width {
            self.rows[row][column + 1] = Cell::blank();
        }
        self.rows[row][column] = Cell::blank();
    }
}

fn clamp_scroll_region(top: &mut usize, bottom: &mut usize, height: usize) {
    *top = (*top).min(height - 1);
    *bottom = (*bottom).min(height - 1);
    if *top >= *bottom {
        *top = 0;
        *bottom = height - 1;
    }
}

fn resize_rows(rows: &mut Vec<Vec<Cell>>, width: usize, height: usize) {
    rows.resize_with(height, || vec![Cell::blank(); width]);
    for row in rows {
        row.resize(width, Cell::blank());
        for column in 0..row.len() {
            if row[column].width == 2 && column + 1 >= width {
                row[column] = Cell::blank();
            } else if row[column].width == 0 && (column == 0 || row[column - 1].width != 2) {
                row[column] = Cell::blank();
            }
        }
    }
}

fn resize_scrollback(scrollback: &mut VecDeque<Vec<Cell>>, width: usize) {
    for row in scrollback {
        row.resize(width, Cell::blank());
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
    fn alternate_screen_preserves_and_restores_primary_content() {
        let mut screen = Screen::new(8, 2, 10);
        screen.write_text("primary");
        let primary_cursor = screen.cursor();

        screen.enter_alternate_screen();
        assert!(screen.is_alternate_screen());
        assert_eq!(line(&screen, 0), "        ");
        screen.write_text("alternate");
        assert_eq!(line(&screen, 0), "alternat");

        screen.leave_alternate_screen();
        assert!(!screen.is_alternate_screen());
        assert_eq!(line(&screen, 0), "primary ");
        assert_eq!(screen.cursor(), primary_cursor);
    }

    #[test]
    fn alternate_screen_entry_is_idempotent() {
        let mut screen = Screen::new(8, 1, 10);
        screen.enter_alternate_screen();
        screen.write_text("one");
        screen.enter_alternate_screen();
        assert_eq!(line(&screen, 0), "one     ");
        screen.leave_alternate_screen();
        assert_eq!(line(&screen, 0), "        ");
    }

    #[test]
    fn resizing_alternate_screen_also_resizes_saved_primary_buffer() {
        let mut screen = Screen::new(8, 2, 10);
        screen.write_text("primary");
        screen.enter_alternate_screen();
        screen.resize(4, 3);
        screen.leave_alternate_screen();

        assert_eq!(screen.width(), 4);
        assert_eq!(screen.height(), 3);
        assert_eq!(line(&screen, 0), "prim");
        assert_eq!(line(&screen, 1), "    ");
    }

    #[test]
    fn reset_exits_alternate_screen_and_clears_primary_scrollback() {
        let mut screen = Screen::new(4, 2, 10);
        screen.write_text("one\r\ntwo\r\ntri");
        screen.enter_alternate_screen();
        screen.write_text("alt");
        screen.reset();

        assert!(!screen.is_alternate_screen());
        assert_eq!(screen.scrollback_len(), 0);
        assert_eq!(line(&screen, 0), "    ");
        assert!(screen.cursor_visible());
    }

    #[test]
    fn line_feed_scrolls_only_inside_the_active_region() {
        let mut screen = Screen::new(4, 4, 10);
        screen.write_text("1111\r\n2222\r\n3333\r\n4444");
        assert!(screen.set_scroll_region(1, 2));
        screen.set_cursor_position(0, 2);
        screen.line_feed();

        assert_eq!(line(&screen, 0), "1111");
        assert_eq!(line(&screen, 1), "3333");
        assert_eq!(line(&screen, 2), "    ");
        assert_eq!(line(&screen, 3), "4444");
        assert_eq!(screen.scrollback_len(), 0);
    }

    #[test]
    fn reverse_index_scrolls_only_inside_the_active_region() {
        let mut screen = Screen::new(4, 4, 10);
        screen.write_text("1111\r\n2222\r\n3333\r\n4444");
        assert!(screen.set_scroll_region(1, 2));
        screen.set_cursor_position(0, 1);
        screen.reverse_index();

        assert_eq!(line(&screen, 0), "1111");
        assert_eq!(line(&screen, 1), "    ");
        assert_eq!(line(&screen, 2), "2222");
        assert_eq!(line(&screen, 3), "4444");
    }

    #[test]
    fn writes_double_width_unicode_cells() {
        let mut screen = Screen::new(4, 2, 10);
        screen.write_text("A界B");

        assert_eq!(line(&screen, 0), "A界 B");
        assert_eq!(screen.cursor(), Cursor { column: 3, row: 0 });
        assert_eq!(screen.row(0).unwrap()[1].width, 2);
        assert_eq!(screen.row(0).unwrap()[2].width, 0);
    }

    #[test]
    fn wide_character_wraps_before_the_last_column() {
        let mut screen = Screen::new(4, 2, 10);
        screen.set_cursor_position(3, 0);
        screen.write_text("界");

        assert_eq!(line(&screen, 0), "    ");
        assert_eq!(line(&screen, 1), "界   ");
    }

    #[test]
    fn overwriting_a_wide_character_continuation_clears_its_lead() {
        let mut screen = Screen::new(4, 1, 10);
        screen.write_text("界");
        screen.set_cursor_position(1, 0);
        screen.write_text("x");

        assert_eq!(line(&screen, 0), " x  ");
        assert_eq!(screen.row(0).unwrap()[0].width, 1);
    }

    #[test]
    fn erase_line_does_not_leave_half_of_a_wide_character() {
        let mut screen = Screen::new(4, 1, 10);
        screen.write_text("界");
        screen.set_cursor_position(1, 0);
        screen.erase_in_line(0);

        assert_eq!(line(&screen, 0), "    ");
    }

    #[test]
    fn scrollback_viewport_moves_through_history_and_back_to_live_output() {
        let mut screen = Screen::new(8, 2, 10);
        screen.write_text("one\r\ntwo\r\nthree\r\nfour");

        assert_eq!(line(&screen, 0), "three   ");
        assert_eq!(line(&screen, 1), "four    ");
        assert!(screen.scroll_view_by(1));
        assert_eq!(screen.scrollback_offset(), 1);
        assert_eq!(
            screen
                .display_row(0)
                .unwrap()
                .iter()
                .map(|cell| cell.character)
                .collect::<String>(),
            "two     "
        );
        assert_eq!(
            screen
                .display_row(1)
                .unwrap()
                .iter()
                .map(|cell| cell.character)
                .collect::<String>(),
            "three   "
        );
        assert!(screen.scroll_view_by(1));
        assert_eq!(
            screen
                .display_row(0)
                .unwrap()
                .iter()
                .map(|cell| cell.character)
                .collect::<String>(),
            "one     "
        );
        assert!(screen.scroll_view_by(-1));
        assert_eq!(screen.scrollback_offset(), 1);
        assert!(screen.scroll_view_by(-20));
        assert_eq!(screen.scrollback_offset(), 0);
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
        screen.write_text("one\r\ntwo\r\nthre\r\nfour");
        assert_eq!(screen.scrollback_len(), 1);
        let saved = screen
            .scrollback_row(0)
            .unwrap()
            .iter()
            .map(|cell| cell.character)
            .collect::<String>();
        assert_eq!(saved, "two ");
        assert_eq!(line(&screen, 0), "thre");
        assert_eq!(line(&screen, 1), "four");
    }

    #[test]
    fn carriage_return_overwrites_from_column_zero() {
        let mut screen = Screen::new(6, 1, 0);
        screen.write_text("abcdef\rXY");
        assert_eq!(line(&screen, 0), "XYcdef");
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
            foreground: Color::Rgb {
                r: 20,
                g: 40,
                b: 60,
            },
            bold: true,
            ..Style::default()
        };
        screen.set_style(style);
        screen.write_text("x");
        assert_eq!(screen.row(0).unwrap()[0].style, style);
    }

    #[test]
    fn erase_line_modes_clear_expected_ranges() {
        let mut screen = Screen::new(6, 1, 0);
        screen.write_text("abcdef");
        screen.set_cursor_position(2, 0);
        screen.erase_in_line(0);
        assert_eq!(line(&screen, 0), "ab    ");
    }

    #[test]
    fn reverse_index_inserts_blank_top_row() {
        let mut screen = Screen::new(4, 2, 0);
        screen.write_text("top\r\nbot");
        screen.set_cursor_position(0, 0);
        screen.reverse_index();
        assert_eq!(line(&screen, 0), "    ");
        assert_eq!(line(&screen, 1), "top ");
    }

    #[test]
    fn erase_display_keeps_cursor_position() {
        let mut screen = Screen::new(4, 2, 0);
        screen.write_text("abc");
        screen.set_cursor_position(2, 1);
        screen.erase_in_display(2);
        assert_eq!(screen.cursor(), Cursor { column: 2, row: 1 });
        assert_eq!(line(&screen, 0), "    ");
    }
}
