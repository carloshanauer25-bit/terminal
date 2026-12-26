//! Compositor-neutral window-management facade.
//!
//! The desktop UI depends only on this facade. The optional Niri implementation
//! is a development adapter; it can be removed and replaced by the future
//! Terminal-owned lightweight window manager without changing application UI
//! or the app registry.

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

trait WindowBackendDriver {
    fn name(&self) -> &'static str;
    fn windows(&self) -> &[ExternalWindow];
    fn error(&self) -> Option<&str>;
    fn refresh_if_due(&mut self);
    fn refresh_now(&mut self);
    fn focus(&self, id: u64) -> Result<(), String>;
    fn close(&self, id: u64) -> Result<(), String>;
    fn toggle_fullscreen(&self, id: u64) -> Result<(), String>;
    fn move_to_workspace(&self, id: u64, workspace: usize) -> Result<(), String>;
}

/// Stable UI-facing window-management API. A missing backend is a supported
/// state: application discovery and launching continue to work without one.
pub struct WindowBackend {
    driver: Option<Box<dyn WindowBackendDriver>>,
}

impl Default for WindowBackend {
    fn default() -> Self {
        let driver = std::env::var_os("NIRI_SOCKET")
            .map(|_| Box::new(NiriDevelopmentBackend::default()) as Box<dyn WindowBackendDriver>);
        Self { driver }
    }
}

impl WindowBackend {
    pub fn windows(&self) -> &[ExternalWindow] {
        self.driver.as_ref().map_or(&[], |driver| driver.windows())
    }

    pub fn error(&self) -> Option<&str> {
        self.driver.as_ref().and_then(|driver| driver.error())
    }

    pub fn backend_name(&self) -> &'static str {
        self.driver
            .as_ref()
            .map_or("No window adapter", |driver| driver.name())
    }

    pub fn available(&self) -> bool {
        self.driver.is_some()
    }

    pub fn refresh_if_due(&mut self) {
        if let Some(driver) = self.driver.as_mut() {
            driver.refresh_if_due();
        }
    }

    pub fn refresh_now(&mut self) {
        if let Some(driver) = self.driver.as_mut() {
            driver.refresh_now();
        }
    }

    pub fn focus(&self, id: u64) -> Result<(), String> {
        self.driver
            .as_ref()
            .ok_or_else(no_backend_error)?
            .focus(id)
    }

    pub fn close(&self, id: u64) -> Result<(), String> {
        self.driver
            .as_ref()
            .ok_or_else(no_backend_error)?
            .close(id)
    }

    pub fn toggle_fullscreen(&self, id: u64) -> Result<(), String> {
        self.driver
            .as_ref()
            .ok_or_else(no_backend_error)?
            .toggle_fullscreen(id)
    }

    pub fn move_to_workspace(&self, id: u64, workspace: usize) -> Result<(), String> {
        self.driver
            .as_ref()
            .ok_or_else(no_backend_error)?
            .move_to_workspace(id, workspace)
    }
}

fn no_backend_error() -> String {
    "No host window-management adapter is available".to_owned()
}

/// Optional development-only adapter. Product code must not depend on Niri.
#[derive(Default)]
struct NiriDevelopmentBackend {
    windows: Vec<ExternalWindow>,
    last_refresh: Option<Instant>,
    error: Option<String>,
}

impl WindowBackendDriver for NiriDevelopmentBackend {
    fn name(&self) -> &'static str {
        "Temporary host window adapter"
    }

    fn windows(&self) -> &[ExternalWindow] {
        &self.windows
    }

    fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    fn refresh_if_due(&mut self) {
        if self
            .last_refresh
            .is_some_and(|last| last.elapsed() < Duration::from_secs(2))
        {
            return;
        }
        self.last_refresh = Some(Instant::now());

        if std::env::var_os("NIRI_SOCKET").is_none() {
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

    fn refresh_now(&mut self) {
        self.last_refresh = None;
        self.refresh_if_due();
    }

    fn focus(&self, id: u64) -> Result<(), String> {
        run_niri_action(&["focus-window", "--id", &id.to_string()])
    }

    fn close(&self, id: u64) -> Result<(), String> {
        run_niri_action(&["close-window", "--id", &id.to_string()])
    }

    fn toggle_fullscreen(&self, id: u64) -> Result<(), String> {
        run_niri_action(&["fullscreen-window", "--id", &id.to_string()])
    }

    fn move_to_workspace(&self, id: u64, workspace: usize) -> Result<(), String> {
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
        .map_err(|error| format!("Could not query temporary host window adapter: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }

    let value: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("Could not parse host window list: {error}"))?;
    parse_window_list(value)
}

fn parse_window_list(value: serde_json::Value) -> Result<Vec<ExternalWindow>, String> {
    let windows = value
        .pointer("/Ok/Windows")
        .or_else(|| value.get("Windows"))
        .or_else(|| value.as_array().map(|_| &value))
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "Host adapter returned an unexpected window-list response".to_owned())?;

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
        return Err(no_backend_error());
    }
    let output = Command::new("niri")
        .args(["msg", "action"])
        .args(arguments)
        .output()
        .map_err(|error| format!("Could not run temporary window adapter action: {error}"))?;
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
    fn parses_host_adapter_reply_and_keeps_window_identity() {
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

    #[test]
    fn window_backend_without_adapter_is_a_valid_state() {
        let backend = WindowBackend { driver: None };
        assert!(!backend.available());
        assert!(backend.windows().is_empty());
        assert_eq!(backend.backend_name(), "No window adapter");
        assert!(backend.focus(1).is_err());
    }
}
