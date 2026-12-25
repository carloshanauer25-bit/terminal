use vte::{Params, Parser as VteParser, Perform};

use super::{Color, Cursor, MouseTracking, Screen, Style};

/// Incremental VT parser backed by the `vte` state machine.
pub struct Parser {
    state: VteParser,
    saved_cursor: Option<Cursor>,
}

impl Default for Parser {
    fn default() -> Self {
        Self::new()
    }
}

impl Parser {
    pub fn new() -> Self {
        Self {
            state: VteParser::new(),
            saved_cursor: None,
        }
    }

    /// Feed raw terminal output. Parser state is retained between calls.
    pub fn advance(&mut self, screen: &mut Screen, bytes: &[u8]) {
        let mut performer = ScreenPerformer {
            screen,
            saved_cursor: &mut self.saved_cursor,
        };
        self.state.advance(&mut performer, bytes);
    }
}

struct ScreenPerformer<'a> {
    screen: &'a mut Screen,
    saved_cursor: &'a mut Option<Cursor>,
}

impl Perform for ScreenPerformer<'_> {
    fn print(&mut self, character: char) {
        self.screen.write_text(&character.to_string());
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            b'\n' | 0x0b | 0x0c => self.screen.line_feed(),
            b'\r' => self.screen.carriage_return(),
            b'\t' => self.screen.write_text("\t"),
            0x08 => self.screen.write_text("\u{0008}"),
            _ => {}
        }
    }

    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], ignore: bool, action: char) {
        if ignore {
            return;
        }

        let values: Vec<u16> = params
            .iter()
            .map(|parameter| parameter.first().copied().unwrap_or(0))
            .collect();
        let dec_mode = values.iter().any(|mode| {
            matches!(
                *mode,
                25 | 47 | 1047 | 1048 | 1049 | 1000 | 1002 | 1003 | 1004 | 1006
            )
        });
        let private_mode = intermediates == b"?" || (matches!(action, 'h' | 'l') && dec_mode);
        if !intermediates.is_empty() && !private_mode {
            return;
        }
        let value = |index: usize, default: u16| {
            values
                .get(index)
                .copied()
                .filter(|value| *value != 0)
                .unwrap_or(default)
        };

        if private_mode {
            match action {
                'h' | 'l' => {
                    let enabled = action == 'h';
                    for mode in &values {
                        match mode {
                            25 => self.screen.set_cursor_visible(enabled),
                            1000 if enabled => self.screen.set_mouse_tracking(MouseTracking::Press),
                            1000 => self.screen.clear_mouse_tracking(MouseTracking::Press),
                            1002 if enabled => {
                                self.screen.set_mouse_tracking(MouseTracking::ButtonMotion)
                            }
                            1002 => self
                                .screen
                                .clear_mouse_tracking(MouseTracking::ButtonMotion),
                            1003 if enabled => {
                                self.screen.set_mouse_tracking(MouseTracking::AnyMotion)
                            }
                            1003 => self.screen.clear_mouse_tracking(MouseTracking::AnyMotion),
                            1004 => self.screen.set_focus_reporting(enabled),
                            1006 => self.screen.set_sgr_mouse(enabled),
                            47 | 1047 | 1049 => {
                                if enabled {
                                    self.screen.enter_alternate_screen();
                                } else {
                                    self.screen.leave_alternate_screen();
                                }
                            }
                            1048 if enabled => *self.saved_cursor = Some(self.screen.cursor()),
                            1048 => {
                                if let Some(cursor) = *self.saved_cursor {
                                    self.screen.set_cursor_position(cursor.column, cursor.row);
                                }
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
            return;
        }

        match action {
            'A' => self.screen.move_cursor_up(value(0, 1) as usize),
            'B' => self.screen.move_cursor_down(value(0, 1) as usize),
            'C' => self.screen.move_cursor_forward(value(0, 1) as usize),
            'D' => self.screen.move_cursor_back(value(0, 1) as usize),
            'E' => {
                self.screen.move_cursor_down(value(0, 1) as usize);
                self.screen.carriage_return();
            }
            'F' => {
                self.screen.move_cursor_up(value(0, 1) as usize);
                self.screen.carriage_return();
            }
            'G' | '`' => {
                let row = self.screen.cursor().row;
                self.screen
                    .set_cursor_position(value(0, 1).saturating_sub(1) as usize, row);
            }
            'd' => {
                let column = self.screen.cursor().column;
                self.screen
                    .set_cursor_position(column, value(0, 1).saturating_sub(1) as usize);
            }
            'H' | 'f' => {
                let row = value(0, 1).saturating_sub(1) as usize;
                let column = value(1, 1).saturating_sub(1) as usize;
                self.screen.set_cursor_position(column, row);
            }
            'J' => self
                .screen
                .erase_in_display(values.first().copied().unwrap_or(0)),
            'K' => self
                .screen
                .erase_in_line(values.first().copied().unwrap_or(0)),
            'S' => self.screen.scroll_region_up(value(0, 1) as usize),
            'T' => self.screen.scroll_region_down(value(0, 1) as usize),
            'm' => self.apply_sgr(&values),
            'r' => {
                let top = value(0, 1).saturating_sub(1) as usize;
                let bottom = value(1, self.screen.height() as u16).saturating_sub(1) as usize;
                self.screen.set_scroll_region(top, bottom);
            }
            's' => *self.saved_cursor = Some(self.screen.cursor()),
            'u' => {
                if let Some(cursor) = *self.saved_cursor {
                    self.screen.set_cursor_position(cursor.column, cursor.row);
                }
            }
            _ => {}
        }
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], ignore: bool, byte: u8) {
        if ignore || !intermediates.is_empty() {
            return;
        }

        match byte {
            b'7' => *self.saved_cursor = Some(self.screen.cursor()),
            b'8' => {
                if let Some(cursor) = *self.saved_cursor {
                    self.screen.set_cursor_position(cursor.column, cursor.row);
                }
            }
            b'D' => self.screen.line_feed(),
            b'E' => {
                self.screen.line_feed();
                self.screen.carriage_return();
            }
            b'M' => self.screen.reverse_index(),
            b'c' => {
                self.screen.reset();
                *self.saved_cursor = None;
            }
            _ => {}
        }
    }
}

impl ScreenPerformer<'_> {
    fn apply_sgr(&mut self, params: &[u16]) {
        let mut style = self.screen.style();
        let mut index = 0;

        if params.is_empty() {
            self.screen.reset_style();
            return;
        }

        while index < params.len() {
            let code = params[index];
            match code {
                0 => style = Style::default(),
                1 => style.bold = true,
                3 => style.italic = true,
                4 => style.underline = true,
                7 => style.inverse = true,
                22 => style.bold = false,
                23 => style.italic = false,
                24 => style.underline = false,
                27 => style.inverse = false,
                30..=37 => style.foreground = Color::Indexed((code - 30) as u8),
                39 => style.foreground = Color::Default,
                40..=47 => style.background = Color::Indexed((code - 40) as u8),
                49 => style.background = Color::Default,
                90..=97 => style.foreground = Color::Indexed((code - 90 + 8) as u8),
                100..=107 => style.background = Color::Indexed((code - 100 + 8) as u8),
                38 | 48 if index + 2 < params.len() => {
                    let foreground = code == 38;
                    match params[index + 1] {
                        5 => {
                            let color = Color::Indexed(params[index + 2].min(255) as u8);
                            if foreground {
                                style.foreground = color;
                            } else {
                                style.background = color;
                            }
                            index += 2;
                        }
                        2 if index + 4 < params.len() => {
                            let color = Color::Rgb {
                                r: params[index + 2].min(255) as u8,
                                g: params[index + 3].min(255) as u8,
                                b: params[index + 4].min(255) as u8,
                            };
                            if foreground {
                                style.foreground = color;
                            } else {
                                style.background = color;
                            }
                            index += 4;
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
            index += 1;
        }

        self.screen.set_style(style);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(screen: &Screen, row: usize) -> String {
        screen
            .row(row)
            .unwrap()
            .iter()
            .map(|cell| cell.character)
            .collect()
    }

    #[test]
    fn decset_and_decrst_switch_alternate_screen() {
        let mut screen = Screen::new(8, 2, 10);
        let mut parser = Parser::new();
        parser.advance(&mut screen, b"primary");
        parser.advance(&mut screen, b"\x1b[?1049h");
        assert!(screen.is_alternate_screen());
        assert_eq!(row(&screen, 0), "        ");
        parser.advance(&mut screen, b"alternate");
        parser.advance(&mut screen, b"\x1b[?1049l");
        assert!(!screen.is_alternate_screen());
        assert_eq!(row(&screen, 0), "primary ");
    }

    #[test]
    fn decset_controls_cursor_visibility() {
        let mut screen = Screen::new(8, 1, 10);
        let mut parser = Parser::new();
        parser.advance(&mut screen, b"\x1b[?25l");
        assert!(!screen.cursor_visible());
        parser.advance(&mut screen, b"\x1b[?25h");
        assert!(screen.cursor_visible());
    }

    #[test]
    fn parses_scroll_region_and_scrolls_within_it() {
        let mut screen = Screen::new(4, 4, 10);
        let mut parser = Parser::new();
        parser.advance(&mut screen, b"1111\r\n2222\r\n3333\r\n4444");
        parser.advance(&mut screen, b"\x1b[2;3r\x1b[3;1H\n");

        assert_eq!(row(&screen, 0), "1111");
        assert_eq!(row(&screen, 1), "3333");
        assert_eq!(row(&screen, 2), "    ");
        assert_eq!(row(&screen, 3), "4444");
        assert_eq!(screen.scrollback_len(), 0);
    }

    #[test]
    fn parses_mouse_tracking_and_sgr_mouse_modes() {
        let mut screen = Screen::new(8, 2, 10);
        let mut parser = Parser::new();

        parser.advance(&mut screen, b"\x1b[?1000h\x1b[?1006h");
        assert_eq!(screen.mouse_tracking(), MouseTracking::Press);
        assert!(screen.sgr_mouse());

        parser.advance(&mut screen, b"\x1b[?1000l\x1b[?1006l");
        assert_eq!(screen.mouse_tracking(), MouseTracking::Disabled);
        assert!(!screen.sgr_mouse());

        parser.advance(&mut screen, b"\x1b[?1002h");
        assert_eq!(screen.mouse_tracking(), MouseTracking::ButtonMotion);
        parser.advance(&mut screen, b"\x1b[?1003h");
        assert_eq!(screen.mouse_tracking(), MouseTracking::AnyMotion);
    }

    #[test]
    fn parses_dec_focus_reporting_mode() {
        let mut screen = Screen::new(8, 2, 10);
        let mut parser = Parser::new();
        parser.advance(&mut screen, b"\x1b[?1004h");
        assert!(screen.focus_reporting());
        parser.advance(&mut screen, b"\x1b[?1004l");
        assert!(!screen.focus_reporting());
    }

    #[test]
    fn parses_sgr_colors_and_text() {
        let mut screen = Screen::new(12, 2, 10);
        let mut parser = Parser::new();
        parser.advance(&mut screen, b"\x1b[31;1mRED");
        assert_eq!(&row(&screen, 0)[..3], "RED");
        let style = screen.row(0).unwrap()[0].style;
        assert_eq!(style.foreground, Color::Indexed(1));
        assert!(style.bold);
    }

    #[test]
    fn parses_cursor_position_and_overwrites() {
        let mut screen = Screen::new(8, 2, 10);
        let mut parser = Parser::new();
        parser.advance(&mut screen, b"abcdef\x1b[1;3HXY");
        assert_eq!(&row(&screen, 0)[..6], "abXYef");
    }

    #[test]
    fn parses_erase_to_end_of_line() {
        let mut screen = Screen::new(6, 1, 10);
        let mut parser = Parser::new();
        parser.advance(&mut screen, b"abcdef\x1b[1;3H\x1b[K");
        assert_eq!(row(&screen, 0), "ab    ");
    }

    #[test]
    fn parser_state_survives_split_input_buffers() {
        let mut screen = Screen::new(8, 1, 10);
        let mut parser = Parser::new();
        parser.advance(&mut screen, b"\x1b[3");
        parser.advance(&mut screen, b"2mOK");
        assert_eq!(
            screen.row(0).unwrap()[0].style.foreground,
            Color::Indexed(2)
        );
        assert_eq!(&row(&screen, 0)[..2], "OK");
    }

    #[test]
    fn parses_24_bit_foreground_color() {
        let mut screen = Screen::new(4, 1, 10);
        let mut parser = Parser::new();
        parser.advance(&mut screen, b"\x1b[38;2;12;34;56mX");
        assert_eq!(
            screen.row(0).unwrap()[0].style.foreground,
            Color::Rgb {
                r: 12,
                g: 34,
                b: 56
            }
        );
    }
}
