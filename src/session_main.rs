//! Launch the nested development compositor and run Terminal Desktop inside it.
//!
//! This is the first end-to-end session path: the shell is a Wayland client of
//! Terminal's compositor instead of a second window on the host desktop.

use std::{
    error::Error,
    ffi::OsString,
    fs,
    os::unix::{
        fs::FileTypeExt,
        net::UnixStream,
    },
    path::{Path, PathBuf},
    process::{Child, Command, ExitCode},
    thread,
    time::{Duration, Instant},
};

const CONTROL_SOCKET: &str = "terminal-compositor-control";
const WAYLAND_SOCKET_PREFIX: &str = "terminal-wayland-";
const STARTUP_TIMEOUT: Duration = Duration::from_secs(12);

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Terminal session: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .ok_or("XDG_RUNTIME_DIR is not set; start the session from a graphical Linux login")?;
    if !runtime_dir.is_dir() {
        return Err(format!("XDG_RUNTIME_DIR does not exist: {}", runtime_dir.display()).into());
    }

    let executable_dir = std::env::current_exe()?
        .parent()
        .ok_or("could not locate the session executable directory")?
        .to_path_buf();
    let compositor_path = sibling_executable(&executable_dir, "terminal-compositor");
    let desktop_path = sibling_executable(&executable_dir, "terminal-desktop");

    if !compositor_path.is_file() {
        return Err(format!("compositor binary not found: {}", compositor_path.display()).into());
    }
    if !desktop_path.is_file() {
        return Err(format!("desktop binary not found: {}", desktop_path.display()).into());
    }

    let mut compositor = Command::new(&compositor_path).spawn()?;
    let startup = wait_for_compositor(&runtime_dir, &mut compositor);
    let wayland_display = match startup {
        Ok(display) => display,
        Err(error) => {
            stop_child(&mut compositor);
            return Err(error);
        }
    };

    let desktop_result = Command::new(&desktop_path)
        .env("WAYLAND_DISPLAY", wayland_display)
        .env("XDG_SESSION_TYPE", "wayland")
        .env("GDK_BACKEND", "wayland")
        .env("QT_QPA_PLATFORM", "wayland")
        .env("SDL_VIDEODRIVER", "wayland")
        .env("ELECTRON_OZONE_PLATFORM_HINT", "wayland")
        .status();

    stop_child(&mut compositor);
    let status = desktop_result?;
    if !status.success() {
        return Err(format!("Terminal Desktop exited with status {status}").into());
    }
    Ok(())
}

fn sibling_executable(directory: &Path, name: &str) -> PathBuf {
    #[cfg(windows)]
    let name = format!("{name}.exe");
    #[cfg(not(windows))]
    let name = name.to_owned();
    directory.join(name)
}

fn wait_for_compositor(
    runtime_dir: &Path,
    compositor: &mut Child,
) -> Result<OsString, Box<dyn Error>> {
    let control_path = runtime_dir.join(CONTROL_SOCKET);
    let deadline = Instant::now() + STARTUP_TIMEOUT;

    while Instant::now() < deadline {
        if let Some(status) = compositor.try_wait()? {
            return Err(format!("compositor exited during startup with status {status}").into());
        }

        if UnixStream::connect(&control_path).is_ok() {
            if let Some(display) = find_wayland_socket(runtime_dir)? {
                return Ok(display);
            }
        }
        thread::sleep(Duration::from_millis(50));
    }

    Err("compositor did not become ready within 12 seconds".into())
}

fn find_wayland_socket(runtime_dir: &Path) -> Result<Option<OsString>, Box<dyn Error>> {
    for entry in fs::read_dir(runtime_dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with(WAYLAND_SOCKET_PREFIX) {
            continue;
        }
        if entry.file_type()?.is_socket() {
            return Ok(Some(name));
        }
    }
    Ok(None)
}

fn stop_child(child: &mut Child) {
    if child.try_wait().ok().flatten().is_none() {
        let _ = child.kill();
    }
    let _ = child.wait();
}
