use std::collections::HashSet;
use std::error::Error;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use fontdue::{Font, FontSettings};
use pixels::{Pixels, SurfaceTexture};
use terminal::{MouseTracking, Terminal};
mod renderer;
use renderer::GpuGlyphRenderer;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Event, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::{Window, WindowAttributes};

const CELL_WIDTH: usize = 10;
const CELL_HEIGHT: usize = 20;
const SCROLLBACK_LIMIT: usize = 10_000;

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
    let mut pixel_height = size.height as usize;
    let mut modifiers = ModifiersState::empty();
    let mut mouse_position = PhysicalPosition::new(0.0, 0.0);
    let mut pressed_mouse_buttons = HashSet::new();
    let mut glyph_renderer =
        GpuGlyphRenderer::new(pixels.device(), pixels.surface_texture_format());
    let columns = (size.width as usize / CELL_WIDTH).max(1);
    let rows = (size.height as usize / CELL_HEIGHT).max(1);
    let shell = bundled_shell();
    let tuios = bundled_tuios();
    let mut terminal = if let Some(tuios) = tuios {
        let tuios_path = tuios.to_string_lossy().into_owned();
        let shell_path = shell.map(|path| path.to_string_lossy().into_owned());
        let mut environment = vec![("COLORTERM", "truecolor")];
        if let Some(shell_path) = shell_path.as_deref() {
            environment.push(("SHELL", shell_path));
        }
        Terminal::spawn_with_env(
            &tuios_path,
            std::iter::empty::<&str>(),
            columns,
            rows,
            SCROLLBACK_LIMIT,
            &environment,
        )?
    } else if let Some(shell) = shell {
        Terminal::spawn(
            shell.to_string_lossy().as_ref(),
            std::iter::empty::<&str>(),
            columns,
            rows,
            SCROLLBACK_LIMIT,
        )?
    } else {
        Terminal::spawn_default(columns, rows, SCROLLBACK_LIMIT)?
    };

    event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now()));
    event_loop.run(move |event, target| match event {
        Event::WindowEvent { window_id, event } if window_id == window.id() => match event {
            WindowEvent::CloseRequested => target.exit(),
            WindowEvent::Resized(size) => {
                if size.width > 0 && size.height > 0 {
                    pixel_width = size.width as usize;
                    pixel_height = size.height as usize;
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
            WindowEvent::Focused(focused) => {
                if terminal.focus_reporting() {
                    let _ = terminal.write_input(if focused { b"\x1b[I" } else { b"\x1b[O" });
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                mouse_position = position;
                let tracking = terminal.screen().mouse_tracking();
                let send_motion = match tracking {
                    MouseTracking::AnyMotion => true,
                    MouseTracking::ButtonMotion => !pressed_mouse_buttons.is_empty(),
                    MouseTracking::Disabled | MouseTracking::Press => false,
                };
                if send_motion {
                    let button =
                        pressed_mouse_button_code(&pressed_mouse_buttons).unwrap_or(3) + 32;
                    let (column, row) = mouse_cell(mouse_position, terminal.screen());
                    let report =
                        mouse_report(terminal.screen().sgr_mouse(), button, column, row, false);
                    let _ = terminal.write_input(&report);
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if state == ElementState::Pressed {
                    pressed_mouse_buttons.insert(button);
                } else {
                    pressed_mouse_buttons.remove(&button);
                }
                if terminal.screen().mouse_tracking() != MouseTracking::Disabled {
                    let (column, row) = mouse_cell(mouse_position, terminal.screen());
                    let report = mouse_report(
                        terminal.screen().sgr_mouse(),
                        mouse_button_code(&button),
                        column,
                        row,
                        state == ElementState::Released,
                    );
                    let _ = terminal.write_input(&report);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let amount = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y as f64,
                    MouseScrollDelta::PixelDelta(position) => position.y / CELL_HEIGHT as f64,
                };
                if terminal.screen().mouse_tracking() != MouseTracking::Disabled {
                    if amount != 0.0 {
                        let button = if amount > 0.0 { 65 } else { 64 };
                        let (column, row) = mouse_cell(mouse_position, terminal.screen());
                        let report =
                            mouse_report(terminal.screen().sgr_mouse(), button, column, row, false);
                        let _ = terminal.write_input(&report);
                    }
                } else if amount != 0.0 {
                    let steps = amount.abs().ceil().max(1.0) as isize;
                    let _ = terminal.scroll_view_by(if amount > 0.0 { steps } else { -steps });
                }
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
                if pixels
                    .render_with(|encoder, render_target, context| {
                        glyph_renderer.render(
                            encoder,
                            render_target,
                            &context.device,
                            &context.queue,
                            terminal.screen(),
                            &font,
                            pixel_width,
                            pixel_height,
                        );
                        Ok(())
                    })
                    .is_err()
                {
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

fn mouse_cell(position: PhysicalPosition<f64>, screen: &terminal::Screen) -> (usize, usize) {
    let column = (position.x.max(0.0) / CELL_WIDTH as f64).floor() as usize;
    let row = (position.y.max(0.0) / CELL_HEIGHT as f64).floor() as usize;
    (
        column.min(screen.width().saturating_sub(1)),
        row.min(screen.height().saturating_sub(1)),
    )
}

fn mouse_button_code(button: &MouseButton) -> u8 {
    match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
        MouseButton::Back => 8,
        MouseButton::Forward => 9,
        MouseButton::Other(number) => (*number).min(31) as u8,
    }
}

fn pressed_mouse_button_code(buttons: &HashSet<MouseButton>) -> Option<u8> {
    [
        MouseButton::Left,
        MouseButton::Middle,
        MouseButton::Right,
        MouseButton::Back,
        MouseButton::Forward,
    ]
    .iter()
    .find(|button| buttons.contains(*button))
    .map(mouse_button_code)
}

fn mouse_report(sgr: bool, button: u8, column: usize, row: usize, release: bool) -> Vec<u8> {
    let x = column + 1;
    let y = row + 1;
    if sgr {
        format!("\x1b[<{button};{x};{y}{}", if release { 'm' } else { 'M' }).into_bytes()
    } else {
        vec![
            0x1b,
            b'[',
            b'M',
            (if release { 3 } else { button }).saturating_add(32),
            (x.min(223) as u8).saturating_add(32),
            (y.min(223) as u8).saturating_add(32),
        ]
    }
}

fn bundled_binary(name: &str) -> Option<std::path::PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let directory = executable.parent()?;
    let candidate = directory.join(name);
    candidate.is_file().then_some(candidate)
}

fn bundled_shell() -> Option<std::path::PathBuf> {
    #[cfg(target_os = "windows")]
    let shell_name = "oursh.exe";
    #[cfg(not(target_os = "windows"))]
    let shell_name = "oursh";
    bundled_binary(shell_name)
}

fn bundled_tuios() -> Option<std::path::PathBuf> {
    #[cfg(target_os = "windows")]
    let tuios_name = "tuios.exe";
    #[cfg(not(target_os = "windows"))]
    let tuios_name = "tuios";
    bundled_binary(tuios_name)
}

fn load_font() -> Result<Font, Box<dyn Error>> {
    let mut configured = std::env::var_os("TERMINAL_FONT_FILE").map(std::path::PathBuf::from);
    if configured.is_none() {
        let root = std::env::var_os("XDG_CONFIG_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".config"))
            });
        if let Some(root) = root {
            if let Ok(settings) = fs::read_to_string(root.join("terminal-desktop/settings.conf")) {
                configured = settings.lines().find_map(|line| {
                    line.strip_prefix("terminal_font_file=")
                        .map(std::path::PathBuf::from)
                });
            }
        }
    }
    if let Some(path) = configured {
        if path.is_file() {
            let bytes = fs::read(&path)?;
            return Font::from_bytes(bytes, FontSettings::default()).map_err(|error| {
                format!("could not load configured font {}: {error}", path.display()).into()
            });
        }
    }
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

#[cfg(test)]
mod mouse_tests {
    use super::*;

    #[test]
    fn sgr_mouse_reports_use_one_based_coordinates() {
        assert_eq!(
            mouse_report(true, 0, 4, 2, false).as_slice(),
            b"\x1b[<0;5;3M"
        );
        assert_eq!(
            mouse_report(true, 2, 0, 0, true).as_slice(),
            b"\x1b[<2;1;1m"
        );
    }

    #[test]
    fn legacy_mouse_release_uses_the_release_button_code() {
        assert_eq!(
            mouse_report(false, 0, 0, 0, true),
            vec![0x1b, b'[', b'M', 35, 33, 33]
        );
    }

    #[test]
    fn mouse_position_is_clamped_to_the_visible_grid() {
        let screen = terminal::Screen::new(8, 4, 10);
        assert_eq!(
            mouse_cell(PhysicalPosition::new(25.0, 45.0), &screen),
            (2, 2)
        );
        assert_eq!(
            mouse_cell(PhysicalPosition::new(999.0, 999.0), &screen),
            (7, 3)
        );
    }
}
