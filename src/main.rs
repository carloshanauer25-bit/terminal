use std::error::Error;
use std::fs;
use std::path::Path;

use fontdue::{Font, FontSettings};
use minifb::{Key, KeyRepeat, Window, WindowOptions};
use terminal::{Color, Screen, Terminal};

const CELL_WIDTH: usize = 10;
const CELL_HEIGHT: usize = 20;
const FONT_SIZE: f32 = 16.0;
const SCROLLBACK_LIMIT: usize = 10_000;

fn main() -> Result<(), Box<dyn Error>> {
    let font = load_font()?;
    let mut columns = 100;
    let mut rows = 35;
    let mut terminal = Terminal::spawn_default(columns, rows, SCROLLBACK_LIMIT)?;

    let mut window = Window::new(
        "Terminal",
        columns * CELL_WIDTH,
        rows * CELL_HEIGHT,
        WindowOptions {
            resize: true,
            ..WindowOptions::default()
        },
    )?;

    let mut buffer = vec![0_u32; columns * CELL_WIDTH * rows * CELL_HEIGHT];

    while window.is_open() {
        terminal.process_output()?;

        let (window_width, window_height) = window.get_size();
        let next_columns = (window_width / CELL_WIDTH).max(1);
        let next_rows = (window_height / CELL_HEIGHT).max(1);
        if next_columns != columns || next_rows != rows {
            columns = next_columns;
            rows = next_rows;
            terminal.resize(columns, rows)?;
            buffer.resize(window_width * window_height, 0);
        }

        for key in window.get_keys_pressed(KeyRepeat::Yes) {
            let shift = window.is_key_down(Key::LeftShift) || window.is_key_down(Key::RightShift);
            let control = window.is_key_down(Key::LeftCtrl) || window.is_key_down(Key::RightCtrl);
            if let Some(bytes) = key_to_bytes(key, shift, control) {
                terminal.write_input(&bytes)?;
            }
        }

        render(
            &mut buffer,
            window_width,
            window_height,
            terminal.screen(),
            &font,
        );
        window.update_with_buffer(&buffer, window_width, window_height)?;

        if terminal.try_wait()?.is_some() {
            break;
        }
    }

    Ok(())
}

fn load_font() -> Result<Font, Box<dyn Error>> {
    let candidates = font_candidates();
    for path in candidates {
        if Path::new(path).exists() {
            let bytes = fs::read(path)?;
            return Font::from_bytes(bytes, FontSettings::default())
                .map_err(|error| format!("could not load font {path}: {error}").into());
        }
    }

    Err("No monospace font found. Install DejaVu Sans Mono or Liberation Mono.".into())
}

#[cfg(target_os = "linux")]
fn font_candidates() -> Vec<&'static str> {
    vec![
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/usr/share/fonts/truetype/liberation2/LiberationMono-Regular.ttf",
        "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
    ]
}

#[cfg(target_os = "macos")]
fn font_candidates() -> Vec<&'static str> {
    vec![
        "/System/Library/Fonts/Menlo.ttc",
        "/System/Library/Fonts/Supplemental/Courier New.ttf",
    ]
}

#[cfg(target_os = "windows")]
fn font_candidates() -> Vec<&'static str> {
    vec![
        "C:\\Windows\\Fonts\\consola.ttf",
        "C:\\Windows\\Fonts\\cour.ttf",
    ]
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn font_candidates() -> Vec<&'static str> {
    Vec::new()
}

fn render(buffer: &mut [u32], width: usize, height: usize, screen: &Screen, font: &Font) {
    buffer.fill(0x10131B);

    for row in 0..screen.height() {
        let Some(cells) = screen.row(row) else {
            continue;
        };

        for (column, cell) in cells.iter().enumerate() {
            let mut style = cell.style;
            if style.inverse {
                std::mem::swap(&mut style.foreground, &mut style.background);
            }

            let foreground = rgb(style.foreground, true, style.bold);
            let background = rgb(style.background, false, false);
            let x = column * CELL_WIDTH;
            let y = row * CELL_HEIGHT;

            fill_rect(
                buffer,
                width,
                height,
                x,
                y,
                CELL_WIDTH,
                CELL_HEIGHT,
                background,
            );

            if cell.character != ' ' && !cell.character.is_control() {
                let (metrics, bitmap) = font.rasterize(cell.character, FONT_SIZE);
                let baseline = y as i32 + CELL_HEIGHT as i32 - 3;
                let glyph_x = x as i32 + metrics.xmin;
                let glyph_y = baseline - metrics.height as i32 - metrics.ymin;

                for gy in 0..metrics.height {
                    for gx in 0..metrics.width {
                        let alpha = bitmap[gy * metrics.width + gx];
                        if alpha == 0 {
                            continue;
                        }
                        let px = glyph_x + gx as i32;
                        let py = glyph_y + gy as i32;
                        blend_pixel(buffer, width, height, px, py, foreground, alpha);
                    }
                }
            }

            if style.underline {
                fill_rect(
                    buffer,
                    width,
                    height,
                    x,
                    y + CELL_HEIGHT - 2,
                    CELL_WIDTH,
                    1,
                    foreground,
                );
            }
        }
    }

    let cursor = screen.cursor();
    if cursor.column < screen.width() && cursor.row < screen.height() {
        let x = cursor.column * CELL_WIDTH;
        let y = cursor.row * CELL_HEIGHT + CELL_HEIGHT - 2;
        fill_rect(buffer, width, height, x, y, CELL_WIDTH, 2, 0xE6EDF3);
    }
}

fn fill_rect(
    buffer: &mut [u32],
    width: usize,
    height: usize,
    x: usize,
    y: usize,
    rect_width: usize,
    rect_height: usize,
    color: u32,
) {
    for py in y..(y + rect_height).min(height) {
        let start = py * width + x.min(width);
        let end = py * width + (x + rect_width).min(width);
        if start < end {
            buffer[start..end].fill(color);
        }
    }
}

fn blend_pixel(
    buffer: &mut [u32],
    width: usize,
    height: usize,
    x: i32,
    y: i32,
    color: u32,
    alpha: u8,
) {
    if x < 0 || y < 0 || x as usize >= width || y as usize >= height {
        return;
    }

    let index = y as usize * width + x as usize;
    let background = buffer[index];
    let a = u32::from(alpha);
    let inverse = 255 - a;
    let red = (((color >> 16) & 0xff) * a + ((background >> 16) & 0xff) * inverse) / 255;
    let green = (((color >> 8) & 0xff) * a + ((background >> 8) & 0xff) * inverse) / 255;
    let blue = ((color & 0xff) * a + (background & 0xff) * inverse) / 255;
    buffer[index] = (red << 16) | (green << 8) | blue;
}

fn rgb(color: Color, foreground: bool, bold: bool) -> u32 {
    match color {
        Color::Default if foreground => 0xD8DEE9,
        Color::Default => 0x10131B,
        Color::Rgb { r, g, b } => (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b),
        Color::Indexed(index) => {
            const ANSI: [u32; 16] = [
                0x282C34, 0xE06C75, 0x98C379, 0xE5C07B, 0x61AFEF, 0xC678DD, 0x56B6C2, 0xABB2BF,
                0x5C6370, 0xE06C75, 0x98C379, 0xE5C07B, 0x61AFEF, 0xC678DD, 0x56B6C2, 0xFFFFFF,
            ];
            match index {
                0..=15 => {
                    ANSI[if bold && index < 8 {
                        index as usize + 8
                    } else {
                        index as usize
                    }]
                }
                16..=231 => {
                    let value = index - 16;
                    let component = |v: u8| if v == 0 { 0 } else { 55 + u32::from(v) * 40 };
                    let r = component(value / 36);
                    let g = component((value % 36) / 6);
                    let b = component(value % 6);
                    (r << 16) | (g << 8) | b
                }
                _ => {
                    let gray = 8 + u32::from(index - 232) * 10;
                    (gray << 16) | (gray << 8) | gray
                }
            }
        }
    }
}

fn key_to_bytes(key: Key, shift: bool, control: bool) -> Option<Vec<u8>> {
    let character = match key {
        Key::A => 'a',
        Key::B => 'b',
        Key::C => 'c',
        Key::D => 'd',
        Key::E => 'e',
        Key::F => 'f',
        Key::G => 'g',
        Key::H => 'h',
        Key::I => 'i',
        Key::J => 'j',
        Key::K => 'k',
        Key::L => 'l',
        Key::M => 'm',
        Key::N => 'n',
        Key::O => 'o',
        Key::P => 'p',
        Key::Q => 'q',
        Key::R => 'r',
        Key::S => 's',
        Key::T => 't',
        Key::U => 'u',
        Key::V => 'v',
        Key::W => 'w',
        Key::X => 'x',
        Key::Y => 'y',
        Key::Z => 'z',
        Key::Key0 => {
            if shift {
                ')'
            } else {
                '0'
            }
        }
        Key::Key1 => {
            if shift {
                '!'
            } else {
                '1'
            }
        }
        Key::Key2 => {
            if shift {
                '@'
            } else {
                '2'
            }
        }
        Key::Key3 => {
            if shift {
                '#'
            } else {
                '3'
            }
        }
        Key::Key4 => {
            if shift { '
        Key::Space => ' ',
        _ => {
            return match key {
                Key::Enter => Some(b"\r".to_vec()),
                Key::Backspace => Some(vec![0x7f]),
                Key::Tab => Some(b"\t".to_vec()),
                Key::Escape => Some(vec![0x1b]),
                Key::Up => Some(b"\x1b[A".to_vec()),
                Key::Down => Some(b"\x1b[B".to_vec()),
                Key::Right => Some(b"\x1b[C".to_vec()),
                Key::Left => Some(b"\x1b[D".to_vec()),
                Key::Home => Some(b"\x1b[H".to_vec()),
                Key::End => Some(b"\x1b[F".to_vec()),
                Key::Delete => Some(b"\x1b[3~".to_vec()),
                Key::PageUp => Some(b"\x1b[5~".to_vec()),
                Key::PageDown => Some(b"\x1b[6~".to_vec()),
                _ => None,
            };
        }
    };

    let character = if shift {
        character.to_ascii_uppercase()
    } else {
        character
    };
    let byte = if control && character.is_ascii_alphabetic() {
        (character.to_ascii_lowercase() as u8) & 0x1f
    } else {
        character as u8
    };
    Some(vec![byte])
}
 } else { '4' }
        }
        Key::Key5 => {
            if shift {
                '%'
            } else {
                '5'
            }
        }
        Key::Key6 => {
            if shift {
                '^'
            } else {
                '6'
            }
        }
        Key::Key7 => {
            if shift {
                '&'
            } else {
                '7'
            }
        }
        Key::Key8 => {
            if shift {
                '*'
            } else {
                '8'
            }
        }
        Key::Key9 => {
            if shift {
                '('
            } else {
                '9'
            }
        }
        Key::Space => ' ',
        _ => return match key {
            Key::Enter => Some(b"\r".to_vec()),
            Key::Backspace => Some(vec![0x7f]),
            Key::Tab => Some(b"\t".to_vec()),
            Key::Escape => Some(vec![0x1b]),
            Key::Up => Some(b"\x1b[A".to_vec()),
            Key::Down => Some(b"\x1b[B".to_vec()),
            Key::Right => Some(b"\x1b[C".to_vec()),
            Key::Left => Some(b"\x1b[D".to_vec()),
            Key::Home => Some(b"\x1b[H".to_vec()),
            Key::End => Some(b"\x1b[F".to_vec()),
            Key::Delete => Some(b"\x1b[3~".to_vec()),
            Key::PageUp => Some(b"\x1b[5~".to_vec()),
            Key::PageDown => Some(b"\x1b[6~".to_vec()),
            _ => None,
        },
    };

    let character = if shift { character.to_ascii_uppercase() } else { character };
    let byte = if control && character.is_ascii_alphabetic() {
        (character.to_ascii_lowercase() as u8) & 0x1f
    } else {
        character as u8
    };
    Some(vec![byte])
}
