//! Temporary development adapter for native-window control through Niri IPC.
//!
//! The desktop UI uses a compositor-neutral surface. Niri is only a development
//! convenience and must never become a product dependency. A future lightweight
//! Terminal-owned window manager can replace this adapter.

use std::process::Command;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalWindow {
    pub id: u64,
    pub title: String,
    pub app_id: String,
    pub pid: Option<i32>,
    pub process_group: Option<i32>,
    pub workspace_id: Option<u64>,
    pub is_focused: bool,
}

#[derive(Default)]
pub struct WindowBackend {
    windows: Vec<ExternalWindow>,
    last_refresh: Option<Instant>,
    error: Option<String>,
}

impl WindowBackend {
    pub fn windows(&self) -> &[ExternalWindow] {
        &self.windows
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Human-readable description of the currently available adapter.
    pub fn backend_name(&self) -> &'static str {
        if self.available() {
            "Development window adapter"
        } else {
            "No window adapter"
        }
    }

    pub fn available(&self) -> bool {
        std::env::var_os("NIRI_SOCKET").is_some()
    }

    /// Refresh at most once every two seconds; this runs from the UI frame loop.
    pub fn refresh_if_due(&mut self) {
        if self
            .last_refresh
            .is_some_and(|last| last.elapsed() < Duration::from_secs(2))
        {
            return;
        }
        self.last_refresh = Some(Instant::now());

        if !self.available() {
            self.windows.clear();
            self.error = None;
            return;
        }

        match list_niri_windows() {
            Ok(windows) => {
                self.windows = windows
                    .into_iter()
                    .filter(|window| window.pid != Some(std::process::id() as i32))
                    .collect();
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub fn refresh_now(&mut self) {
        self.last_refresh = None;
        self.refresh_if_due();
    }

    pub fn focus(&self, id: u64) -> Result<(), String> {
        run_niri_action(&["focus-window", "--id", &id.to_string()])
    }

    pub fn close(&self, id: u64) -> Result<(), String> {
        run_niri_action(&["close-window", "--id", &id.to_string()])
    }

    pub fn toggle_fullscreen(&self, id: u64) -> Result<(), String> {
        run_niri_action(&["fullscreen-window", "--id", &id.to_string()])
    }

    pub fn move_to_workspace(&self, id: u64, workspace: usize) -> Result<(), String> {
        run_niri_action(&[
            "move-window-to-workspace",
            "--window-id",
            &id.to_string(),
            &workspace.to_string(),
            "--focus",
            "false",
        ])
    }
}

fn list_niri_windows() -> Result<Vec<ExternalWindow>, String> {
    let output = Command::new("niri")
        .args(["msg", "--json", "windows"])
        .output()
        .map_err(|error| format!("Could not run niri msg: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }

    let value: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("Could not parse Niri window list: {error}"))?;
    parse_window_list(value)
}

fn parse_window_list(value: serde_json::Value) -> Result<Vec<ExternalWindow>, String> {
    let windows = value
        .pointer("/Ok/Windows")
        .or_else(|| value.get("Windows"))
        .or_else(|| value.as_array().map(|_| &value))
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "Niri returned an unexpected window-list response".to_owned())?;

    Ok(windows
        .iter()
        .filter_map(|window| {
            Some(ExternalWindow {
                id: window.get("id")?.as_u64()?,
                title: window
                    .get("title")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("Untitled window")
                    .to_owned(),
                app_id: window
                    .get("app_id")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("unknown")
                    .to_owned(),
                pid: window
                    .get("pid")
                    .and_then(serde_json::Value::as_i64)
                    .and_then(|pid| i32::try_from(pid).ok()),
                process_group: window
                    .get("pid")
                    .and_then(serde_json::Value::as_i64)
                    .and_then(|pid| i32::try_from(pid).ok())
                    .and_then(process_group_for_pid),
                workspace_id: window
                    .get("workspace_id")
                    .and_then(serde_json::Value::as_u64),
                is_focused: window
                    .get("is_focused")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false),
            })
        })
        .collect())
}

#[cfg(unix)]
fn process_group_for_pid(pid: i32) -> Option<i32> {
    let group = unsafe { libc::getpgid(pid) };
    (group >= 0).then_some(group)
}

#[cfg(not(unix))]
fn process_group_for_pid(_pid: i32) -> Option<i32> {
    None
}

fn run_niri_action(arguments: &[&str]) -> Result<(), String> {
    if std::env::var_os("NIRI_SOCKET").is_none() {
        return Err("The development window adapter is not available in this session".to_owned());
    }
    let output = Command::new("niri")
        .args(["msg", "action"])
        .args(arguments)
        .output()
        .map_err(|error| format!("Could not run niri msg action: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_niri_reply_and_keeps_window_identity() {
        let value = serde_json::json!({
            "Ok": {
                "Windows": [{
                    "id": 42,
                    "title": "Game",
                    "app_id": "steam_app_123",
                    "pid": 9001,
                    "workspace_id": 3,
                    "is_focused": true
                }]
            }
        });
        let windows = parse_window_list(value).unwrap();
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].id, 42);
        assert_eq!(windows[0].title, "Game");
        assert_eq!(windows[0].app_id, "steam_app_123");
        assert_eq!(windows[0].pid, Some(9001));
        assert_eq!(windows[0].workspace_id, Some(3));
        assert!(windows[0].is_focused);
    }

    #[test]
    fn missing_optional_window_metadata_has_safe_defaults() {
        let windows = parse_window_list(serde_json::json!({
            "Windows": [{"id": 7}]
        }))
        .unwrap();
        assert_eq!(windows[0].title, "Untitled window");
        assert_eq!(windows[0].app_id, "unknown");
        assert_eq!(windows[0].pid, None);
        assert_eq!(windows[0].workspace_id, None);
        assert!(!windows[0].is_focused);
    }
}
