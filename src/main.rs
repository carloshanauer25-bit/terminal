use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use fontdue::{Font, FontSettings};
use pixels::{Pixels, SurfaceTexture};
use terminal::{Color, Screen, Terminal};
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, Event, WindowEvent};
use winit::event_loop::{ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::{Window, WindowAttributes};

const CELL_WIDTH: usize = 10;
const CELL_HEIGHT: usize = 20;
const FONT_SIZE: f32 = 16.0;
const SCROLLBACK_LIMIT: usize = 10_000;
const GLYPH_CACHE_LIMIT: usize = 4_096;

fn main() -> Result<(), Box<dyn Error>> {
    let font = load_font()?;
    let event_loop = EventLoop::new()?;
    let initial_width = 100 * CELL_WIDTH;
    let initial_height = 35 * CELL_HEIGHT;
    let window = Arc::new(
        event_loop.create_window(
            WindowAttributes::default()
                .with_title("Terminal")
                .with_inner_size(PhysicalSize::new(
                    initial_width as u32,
                    initial_height as u32,
                ))
                .with_min_inner_size(PhysicalSize::new(320, 200)),
        )?,
    );

    let size = window.inner_size();
    let surface = SurfaceTexture::new(size.width, size.height, window.clone());
    let mut pixels = Pixels::new(size.width, size.height, surface)?;
    let mut pixel_width = size.width as usize;
    let mut modifiers = ModifiersState::empty();
    let mut glyph_cache = HashMap::with_capacity(256);
    let shell = bundled_shell();
    let mut terminal = if let Some(shell) = shell {
        Terminal::spawn(
            shell.to_string_lossy().as_ref(),
            std::iter::empty::<&str>(),
            (size.width as usize / CELL_WIDTH).max(1),
            (size.height as usize / CELL_HEIGHT).max(1),
            SCROLLBACK_LIMIT,
        )?
    } else {
        Terminal::spawn_default(
            (size.width as usize / CELL_WIDTH).max(1),
            (size.height as usize / CELL_HEIGHT).max(1),
            SCROLLBACK_LIMIT,
        )?
    };

    event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now()));
    event_loop.run(move |event, target| match event {
        Event::WindowEvent { window_id, event } if window_id == window.id() => match event {
            WindowEvent::CloseRequested => target.exit(),
            WindowEvent::Resized(size) => {
                if size.width > 0 && size.height > 0 {
                    pixel_width = size.width as usize;
                    if pixels.resize_surface(size.width, size.height).is_ok()
                        && pixels.resize_buffer(size.width, size.height).is_ok()
                    {
                        let columns = (size.width as usize / CELL_WIDTH).max(1);
                        let rows = (size.height as usize / CELL_HEIGHT).max(1);
                        let _ = terminal.resize(columns, rows);
                    }
                }
            }
            WindowEvent::ModifiersChanged(state) => {
                modifiers = state.state();
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                let control = modifiers.control_key();
                if !control {
                    if let Some(text) = event.text.as_ref() {
                        if !text.is_empty() && !text.chars().all(char::is_control) {
                            let _ = terminal.write_input(text.as_bytes());
                        }
                    }
                }
                if let Some(bytes) = special_key_to_bytes(event.physical_key, control) {
                    let _ = terminal.write_input(&bytes);
                }
            }
            WindowEvent::RedrawRequested => {
                let _ = terminal.process_output();
                render(
                    pixels.frame_mut(),
                    pixel_width,
                    terminal.screen(),
                    &font,
                    &mut glyph_cache,
                );
                if pixels.render().is_err() {
                    target.exit();
                }
            }
            _ => {}
        },
        Event::AboutToWait => {
            window.request_redraw();
            target.set_control_flow(ControlFlow::WaitUntil(
                Instant::now() + Duration::from_millis(16),
            ));
        }
        _ => {}
    })?;
    Ok(())
}

fn bundled_shell() -> Option<std::path::PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let directory = executable.parent()?;
    #[cfg(target_os = "windows")]
    let shell_name = "oursh.exe";
    #[cfg(not(target_os = "windows"))]
    let shell_name = "oursh";
    let shell = directory.join(shell_name);
    shell.is_file().then_some(shell)
}

fn load_font() -> Result<Font, Box<dyn Error>> {
    for path in font_candidates() {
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

fn render(
    frame: &mut [u8],
    width: usize,
    screen: &Screen,
    font: &Font,
    glyph_cache: &mut HashMap<char, (fontdue::Metrics, Vec<u8>)>,
) {
    for pixel in frame.chunks_exact_mut(4) {
        pixel.copy_from_slice(&[16, 19, 27, 255]);
    }

    let width = width.max(1);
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
            fill_rect(frame, width, x, y, CELL_WIDTH, CELL_HEIGHT, background);

            if cell.character != ' ' && !cell.character.is_control() {
                if glyph_cache.len() >= GLYPH_CACHE_LIMIT
                    && !glyph_cache.contains_key(&cell.character)
                {
                    glyph_cache.clear();
                }
                let (metrics, bitmap) = glyph_cache
                    .entry(cell.character)
                    .or_insert_with(|| font.rasterize(cell.character, FONT_SIZE));
                let baseline = y as i32 + CELL_HEIGHT as i32 - 3;
                let glyph_x = x as i32 + metrics.xmin;
                let glyph_y = baseline - metrics.height as i32 - metrics.ymin;
                for gy in 0..metrics.height {
                    for gx in 0..metrics.width {
                        let alpha = bitmap[gy * metrics.width + gx];
                        if alpha != 0 {
                            blend_pixel(
                                frame,
                                width,
                                glyph_x + gx as i32,
                                glyph_y + gy as i32,
                                foreground,
                                alpha,
                            );
                        }
                    }
                }
            }
            if style.underline {
                fill_rect(
                    frame,
                    width,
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
    if screen.cursor_visible()
        && cursor.column < screen.width()
        && cursor.row < screen.height()
    {
        fill_rect(
            frame,
            width,
            cursor.column * CELL_WIDTH,
            cursor.row * CELL_HEIGHT + CELL_HEIGHT - 2,
            CELL_WIDTH,
            2,
            0xE6EDF3,
        );
    }
}

fn fill_rect(
    frame: &mut [u8],
    width: usize,
    x: usize,
    y: usize,
    rect_width: usize,
    rect_height: usize,
    color: u32,
) {
    let height = frame.len() / 4 / width;
    for py in y..(y + rect_height).min(height) {
        for px in x..(x + rect_width).min(width) {
            let index = (py * width + px) * 4;
            frame[index] = (color >> 16) as u8;
            frame[index + 1] = (color >> 8) as u8;
            frame[index + 2] = color as u8;
            frame[index + 3] = 255;
        }
    }
}

fn blend_pixel(frame: &mut [u8], width: usize, x: i32, y: i32, color: u32, alpha: u8) {
    let height = frame.len() / 4 / width;
    if x < 0 || y < 0 || x as usize >= width || y as usize >= height {
        return;
    }
    let index = (y as usize * width + x as usize) * 4;
    let a = u32::from(alpha);
    let inverse = 255 - a;
    for (offset, shift) in [(0, 16), (1, 8), (2, 0)] {
        let foreground = (color >> shift) & 0xff;
        let background = u32::from(frame[index + offset]);
        frame[index + offset] = ((foreground * a + background * inverse) / 255) as u8;
    }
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
                    let component = |value: u8| {
                        if value == 0 {
                            0
                        } else {
                            55 + u32::from(value) * 40
                        }
                    };
                    let red = component(value / 36);
                    let green = component((value % 36) / 6);
                    let blue = component(value % 6);
                    (red << 16) | (green << 8) | blue
                }
                _ => {
                    let gray = 8 + u32::from(index - 232) * 10;
                    (gray << 16) | (gray << 8) | gray
                }
            }
        }
    }
}

fn special_key_to_bytes(key: PhysicalKey, control: bool) -> Option<Vec<u8>> {
    let PhysicalKey::Code(code) = key else {
        return None;
    };
    match code {
        KeyCode::Enter => Some(b"\r".to_vec()),
        KeyCode::Backspace => Some(vec![0x7f]),
        KeyCode::Tab => Some(b"\t".to_vec()),
        KeyCode::Escape => Some(vec![0x1b]),
        KeyCode::ArrowUp => Some(b"\x1b[A".to_vec()),
        KeyCode::ArrowDown => Some(b"\x1b[B".to_vec()),
        KeyCode::ArrowRight => Some(b"\x1b[C".to_vec()),
        KeyCode::ArrowLeft => Some(b"\x1b[D".to_vec()),
        KeyCode::Home => Some(b"\x1b[H".to_vec()),
        KeyCode::End => Some(b"\x1b[F".to_vec()),
        KeyCode::Delete => Some(b"\x1b[3~".to_vec()),
        KeyCode::PageUp => Some(b"\x1b[5~".to_vec()),
        KeyCode::PageDown => Some(b"\x1b[6~".to_vec()),
        KeyCode::KeyC if control => Some(vec![0x03]),
        KeyCode::KeyD if control => Some(vec![0x04]),
        KeyCode::KeyZ if control => Some(vec![0x1a]),
        _ => None,
    }
}
