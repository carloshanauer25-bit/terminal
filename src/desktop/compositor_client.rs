//! Local JSON control client for Terminal's own Wayland compositor.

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
    if request("ping", &serde_json::json!({})).is_err() {
        let executable_path = compositor_executable()?;
        registry.spawn_managed_process("builtin:terminal-compositor", &executable_path, &[])?;

        let mut ready = false;
        for _ in 0..80 {
            if request("ping", &serde_json::json!({})).is_ok() {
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

    let response = request(
        "launch",
        &serde_json::json!({
            "app_id": app_id,
            "executable": executable,
            "args": arguments,
        }),
    )?;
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
pub fn request(command: &str, payload: &serde_json::Value) -> Result<serde_json::Value, String> {
    use std::{
        io::{Read, Write},
        net::Shutdown,
        os::unix::net::UnixStream,
    };

    let socket = control_socket_path()?;
    let mut stream = UnixStream::connect(&socket)
        .map_err(|error| format!("Could not connect to Terminal compositor: {error}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));

    let mut request = payload.clone();
    request["command"] = serde_json::Value::String(command.to_owned());
    request["protocol"] = serde_json::json!(1);
    stream
        .write_all(request.to_string().as_bytes())
        .map_err(|error| format!("Could not send compositor request: {error}"))?;
    stream
        .shutdown(Shutdown::Write)
        .map_err(|error| format!("Could not finish compositor request: {error}"))?;

    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .map_err(|error| format!("Could not read compositor response: {error}"))?;
    let response: serde_json::Value = serde_json::from_str(&response)
        .map_err(|error| format!("Compositor returned invalid JSON: {error}"))?;
    if response.get("protocol").and_then(serde_json::Value::as_u64) != Some(1) {
        return Err(
            "Terminal compositor returned an unsupported control protocol version".to_owned(),
        );
    }
    if !response
        .get("ok")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
    {
        return Err(response
            .get("error")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("Compositor rejected the request")
            .to_owned());
    }
    Ok(response)
}

#[cfg(not(unix))]
pub fn request(_command: &str, _payload: &serde_json::Value) -> Result<serde_json::Value, String> {
    Err("Terminal compositor control is currently supported on Linux/Unix only".to_owned())
}

#[cfg(unix)]
fn control_socket_path() -> Result<PathBuf, String> {
    let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| {
            "XDG_RUNTIME_DIR is not set; cannot locate Terminal compositor".to_owned()
        })?;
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
    Err("terminal-compositor was not found beside Terminal Desktop or on PATH. Build both binaries with: cargo build --features compositor --bins".to_owned())
}
