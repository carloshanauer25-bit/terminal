use std::io;
use std::path::PathBuf;
use std::time::Duration;

use crate::terminal::{Color, Terminal};
use eframe::egui::text::LayoutJob;
use eframe::egui::{self, Color32, FontId, TextFormat, Vec2};

const DEFAULT_FOREGROUND: Color32 = Color32::from_rgb(220, 226, 236);
const DEFAULT_BACKGROUND: Color32 = Color32::from_rgb(10, 13, 19);
const CELL_WIDTH: f32 = 8.0;
const CELL_HEIGHT: f32 = 18.0;

pub struct TerminalPane {
    terminal: Terminal,
    columns: usize,
    rows: usize,
    last_error: Option<String>,
}

impl TerminalPane {
    pub fn new() -> io::Result<Self> {
        let columns = 72;
        let rows = 16;
        let terminal = if let Some(shell) = bundled_oursh() {
            Terminal::spawn(
                shell.to_string_lossy().as_ref(),
                std::iter::empty::<&str>(),
                columns,
                rows,
                10_000,
            )?
        } else {
            Terminal::spawn_default(columns, rows, 10_000)?
        };

        Ok(Self::from_terminal(terminal, columns, rows))
    }

    /// Launch an existing terminal application (for example, Yazi) in its own PTY.
    pub fn new_command(program: &str, args: &[&str]) -> io::Result<Self> {
        let columns = 72;
        let rows = 16;
        let terminal = Terminal::spawn(program, args, columns, rows, 10_000)?;
        Ok(Self::from_terminal(terminal, columns, rows))
    }

    fn from_terminal(terminal: Terminal, columns: usize, rows: usize) -> Self {
        Self {
            terminal,
            columns,
            rows,
            last_error: None,
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, active: bool) {
        let available = ui.available_size();
        let columns = ((available.x.max(80.0) - 24.0) / CELL_WIDTH)
            .floor()
            .max(20.0) as usize;
        let rows = ((available.y.max(80.0) - 24.0) / CELL_HEIGHT)
            .floor()
            .max(4.0) as usize;

        if columns != self.columns || rows != self.rows {
            if let Err(error) = self.terminal.resize(columns, rows) {
                self.last_error = Some(error.to_string());
            } else {
                self.columns = columns;
                self.rows = rows;
            }
        }

        if let Err(error) = self.terminal.process_output() {
            self.last_error = Some(error.to_string());
        }

        if active {
            self.forward_input(ui.ctx());
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        } else {
            ui.ctx().request_repaint_after(Duration::from_millis(80));
        }

        egui::Frame::new()
            .fill(DEFAULT_BACKGROUND)
            .corner_radius(egui::CornerRadius::same(0))
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.vertical(|ui| {
                    for row_index in 0..self.terminal.screen().height() {
                        let Some(cells) = self.terminal.screen().display_row(row_index) else {
                            continue;
                        };
                        let mut job = LayoutJob::default();
                        for (column, cell) in cells.iter().enumerate() {
                            let mut foreground = color_to_egui(cell.style.foreground, true);
                            let mut background = color_to_egui(cell.style.background, false);
                            if cell.style.inverse {
                                std::mem::swap(&mut foreground, &mut background);
                            }
                            let cursor = self.terminal.screen().cursor();
                            let is_cursor = active
                                && self.terminal.screen().cursor_visible()
                                && self.terminal.screen().scrollback_offset() == 0
                                && cursor.row == row_index
                                && cursor.column == column;
                            if is_cursor {
                                std::mem::swap(&mut foreground, &mut background);
                            }
                            let mut format = TextFormat {
                                font_id: FontId::monospace(13.0),
                                color: foreground,
                                background,
                                italics: cell.style.italic,
                                underline: if cell.style.underline {
                                    egui::Stroke::new(1.0, foreground)
                                } else {
                                    egui::Stroke::NONE
                                },
                                ..Default::default()
                            };
                            if cell.width == 0 {
                                continue;
                            }
                            if cell.style.bold {
                                format.font_id = FontId::monospace(13.0);
                            }
                            job.append(&cell.character.to_string(), 0.0, format);
                        }
                        ui.add_sized(
                            Vec2::new(ui.available_width(), CELL_HEIGHT),
                            egui::Label::new(job).wrap_mode(egui::TextWrapMode::Extend),
                        );
                    }
                });
                if let Some(error) = &self.last_error {
                    ui.colored_label(Color32::LIGHT_RED, error);
                }
            });
    }

    fn forward_input(&mut self, ctx: &egui::Context) {
        let events = ctx.input(|input| input.events.clone());
        for event in events {
            match event {
                egui::Event::Text(text) => {
                    if !text.is_empty() {
                        if let Err(error) = self.terminal.write_input(text.as_bytes()) {
                            self.last_error = Some(error.to_string());
                        }
                    }
                }
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    let bytes: Option<&[u8]> = if modifiers.ctrl {
                        match key {
                            egui::Key::C => Some(&[0x03]),
                            egui::Key::D => Some(&[0x04]),
                            egui::Key::Z => Some(&[0x1a]),
                            _ => None,
                        }
                    } else {
                        match key {
                            egui::Key::Enter => Some(b"\r"),
                            egui::Key::Backspace => Some(&[0x7f]),
                            egui::Key::Tab => Some(b"\t"),
                            egui::Key::Escape => Some(&[0x1b]),
                            egui::Key::ArrowUp => Some(b"\x1b[A"),
                            egui::Key::ArrowDown => Some(b"\x1b[B"),
                            egui::Key::ArrowRight => Some(b"\x1b[C"),
                            egui::Key::ArrowLeft => Some(b"\x1b[D"),
                            egui::Key::Home => Some(b"\x1b[H"),
                            egui::Key::End => Some(b"\x1b[F"),
                            egui::Key::Delete => Some(b"\x1b[3~"),
                            egui::Key::PageUp => Some(b"\x1b[5~"),
                            egui::Key::PageDown => Some(b"\x1b[6~"),
                            _ => None,
                        }
                    };
                    if let Some(bytes) = bytes {
                        if let Err(error) = self.terminal.write_input(bytes) {
                            self.last_error = Some(error.to_string());
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

fn bundled_oursh() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let directory = executable.parent()?;
    #[cfg(target_os = "windows")]
    let name = "oursh.exe";
    #[cfg(not(target_os = "windows"))]
    let name = "oursh";
    let path = directory.join(name);
    path.is_file().then_some(path)
}

fn color_to_egui(color: Color, foreground: bool) -> Color32 {
    match color {
        Color::Default if foreground => DEFAULT_FOREGROUND,
        Color::Default => DEFAULT_BACKGROUND,
        Color::Rgb { r, g, b } => Color32::from_rgb(r, g, b),
        Color::Indexed(index) => indexed_color(index),
    }
}

fn indexed_color(index: u8) -> Color32 {
    const ANSI: [[u8; 3]; 16] = [
        [0, 0, 0],
        [205, 49, 49],
        [13, 188, 121],
        [229, 229, 16],
        [36, 114, 200],
        [188, 63, 188],
        [17, 168, 205],
        [229, 229, 229],
        [102, 102, 102],
        [241, 76, 76],
        [35, 209, 139],
        [245, 245, 67],
        [59, 142, 234],
        [214, 112, 214],
        [41, 184, 219],
        [255, 255, 255],
    ];
    if index < 16 {
        let [r, g, b] = ANSI[index as usize];
        return Color32::from_rgb(r, g, b);
    }
    if index < 232 {
        let value = index - 16;
        let component = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
        let [r, g, b] = [
            component(value / 36),
            component((value / 6) % 6),
            component(value % 6),
        ];
        return Color32::from_rgb(r, g, b);
    }
    let gray = 8 + (index.saturating_sub(232)).min(23) * 10;
    Color32::from_gray(gray)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexed_color_cube_maps_to_rgb() {
        assert_eq!(indexed_color(196), Color32::from_rgb(255, 0, 0));
        assert_eq!(indexed_color(232), Color32::from_gray(8));
        assert_eq!(indexed_color(255), Color32::from_gray(238));
    }
}
