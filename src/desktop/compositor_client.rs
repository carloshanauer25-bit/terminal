//! Local control client for Terminal's own Wayland compositor.

use std::path::PathBuf;
use std::time::Duration;

use super::app_registry::AppRegistry;

#[cfg(unix)]
pub fn launch(
    registry: &mut AppRegistry,
    app_id: &str,
    executable: &str,
    arguments: &[String],
) -> Result<Option<i32>, String> {
    use std::{
        io::{Read, Write},
        os::unix::net::{Shutdown, UnixStream},
    };

    let socket = control_socket_path()?;
    if UnixStream::connect(&socket).is_err() {
        let executable = compositor_executable()?;
        registry.spawn_managed_process(
            "builtin:terminal-compositor",
            &executable,
            &[],
        )?;

        let mut ready = false;
        for _ in 0..80 {
            if UnixStream::connect(&socket).is_ok() {
                ready = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        if !ready {
            return Err(
                "Terminal compositor did not create its control socket. Check its startup logs and Wayland/EGL dependencies."
                    .to_owned(),
            );
        }
    }

    let mut stream = UnixStream::connect(&socket)
        .map_err(|error| format!("Could not connect to Terminal compositor: {error}"))?;
    let request = serde_json::json!({
        "app_id": app_id,
        "executable": executable,
        "args": arguments,
    });
    stream
        .write_all(request.to_string().as_bytes())
        .map_err(|error| format!("Could not send compositor launch request: {error}"))?;
    stream
        .shutdown(Shutdown::Write)
        .map_err(|error| format!("Could not finish compositor launch request: {error}"))?;

    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .map_err(|error| format!("Could not read compositor launch response: {error}"))?;
    let response: serde_json::Value = serde_json::from_str(&response)
        .map_err(|error| format!("Compositor returned an invalid response: {error}"))?;
    if !response
        .get("ok")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
    {
        return Err(response
            .get("error")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("Compositor rejected the launch request")
            .to_owned());
    }

    Ok(response
        .get("process_group")
        .and_then(serde_json::Value::as_i64)
        .and_then(|value| i32::try_from(value).ok()))
}

#[cfg(not(unix))]
pub fn launch(
    _registry: &mut AppRegistry,
    _app_id: &str,
    _executable: &str,
    _arguments: &[String],
) -> Result<Option<i32>, String> {
    Err("Terminal's Wayland compositor is currently supported on Linux/Unix only".to_owned())
}

#[cfg(unix)]
fn control_socket_path() -> Result<PathBuf, String> {
    let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| "XDG_RUNTIME_DIR is not set; cannot locate Terminal compositor".to_owned())?;
    Ok(runtime_dir.join("terminal-compositor-control"))
}

#[cfg(unix)]
fn compositor_executable() -> Result<String, String> {
    let current = std::env::current_exe()
        .map_err(|error| format!("Could not locate Terminal Desktop executable: {error}"))?;
    if let Some(directory) = current.parent() {
        let sibling = directory.join("terminal-compositor");
        if sibling.is_file() {
            return Ok(sibling.to_string_lossy().into_owned());
        }
    }

    if let Some(path) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&path) {
            let candidate = directory.join("terminal-compositor");
            if candidate.is_file() {
                return Ok(candidate.to_string_lossy().into_owned());
            }
        }
    }

    Err(
        "terminal-compositor was not found beside Terminal Desktop or on PATH. Build both binaries with: cargo build --features compositor --bins"
            .to_owned(),
    )
}
