use std::error::Error;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use fontdue::{Font, FontSettings};
use pixels::{Pixels, SurfaceTexture};
use terminal::Terminal;
mod renderer;
use renderer::GpuGlyphRenderer;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, Event, WindowEvent};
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
    let mut glyph_renderer =
        GpuGlyphRenderer::new(pixels.device(), pixels.surface_texture_format());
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
}\n\nfn special_key_to_bytes(key: PhysicalKey, control: bool) -> Option<Vec<u8>> {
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
