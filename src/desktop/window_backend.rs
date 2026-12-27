//! Window-management adapter backed exclusively by Terminal's compositor IPC.

use std::time::{Duration, Instant};

use super::compositor_client;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalWindow {
    pub id: u64,
    pub title: String,
    pub app_id: String,
    pub pid: Option<i32>,
    pub process_group: Option<i32>,
    pub workspace_id: Option<u64>,
    pub is_focused: bool,
    pub minimized: bool,
    pub maximized: bool,
}

#[derive(Default)]
pub struct WindowBackend {
    windows: Vec<ExternalWindow>,
    error: Option<String>,
    available: bool,
    last_refresh: Option<Instant>,
}

impl WindowBackend {
    pub fn windows(&self) -> &[ExternalWindow] {
        &self.windows
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn backend_name(&self) -> &'static str {
        if self.available {
            "Terminal compositor"
        } else {
            "Terminal compositor (not connected)"
        }
    }

    pub fn available(&self) -> bool {
        self.available
    }

    pub fn refresh_if_due(&mut self) {
        if self
            .last_refresh
            .is_none_or(|last| last.elapsed() >= Duration::from_millis(400))
        {
            self.refresh_now();
        }
    }

    pub fn refresh_now(&mut self) {
        self.last_refresh = Some(Instant::now());
        match compositor_client::request("list", &serde_json::json!({})) {
            Ok(response) => {
                let windows = response
                    .get("windows")
                    .and_then(serde_json::Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                self.windows = windows.iter().filter_map(parse_window).collect();
                self.available = true;
                self.error = None;
            }
            Err(error) => {
                self.available = false;
                self.windows.clear();
                self.error = Some(error);
            }
        }
    }

    pub fn focus(&self, id: u64) -> Result<(), String> {
        self.command("focus", serde_json::json!({ "id": id }))
    }

    pub fn close(&self, id: u64) -> Result<(), String> {
        self.command("close", serde_json::json!({ "id": id }))
    }

    pub fn toggle_fullscreen(&self, id: u64) -> Result<(), String> {
        self.command("fullscreen", serde_json::json!({ "id": id }))
    }

    pub fn toggle_maximize(&self, id: u64) -> Result<(), String> {
        self.command("maximize", serde_json::json!({ "id": id }))
    }

    pub fn move_to_workspace(&self, id: u64, workspace: usize) -> Result<(), String> {
        self.command(
            "move_workspace",
            serde_json::json!({ "id": id, "workspace": workspace }),
        )
    }

    pub fn set_workspace(&self, workspace: usize) -> Result<(), String> {
        self.command("workspace", serde_json::json!({ "workspace": workspace }))
    }

    pub fn arrange_workspace(&self, layout: &str) -> Result<(), String> {
        self.command("arrange", serde_json::json!({ "layout": layout }))
    }

    pub fn minimize(&self, id: u64) -> Result<(), String> {
        self.command("minimize", serde_json::json!({ "id": id }))
    }

    pub fn restore(&self, id: u64) -> Result<(), String> {
        self.command("restore", serde_json::json!({ "id": id }))
    }

    pub fn move_window(&self, id: u64, x: i32, y: i32) -> Result<(), String> {
        self.command("move", serde_json::json!({ "id": id, "x": x, "y": y }))
    }

    pub fn resize(&self, id: u64, width: u32, height: u32) -> Result<(), String> {
        self.command(
            "resize",
            serde_json::json!({ "id": id, "width": width, "height": height }),
        )
    }

    fn command(&self, name: &str, payload: serde_json::Value) -> Result<(), String> {
        compositor_client::request(name, &payload).map(|_| ())
    }
}

fn parse_window(value: &serde_json::Value) -> Option<ExternalWindow> {
    Some(ExternalWindow {
        id: value.get("id")?.as_u64()?,
        title: value
            .get("title")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        app_id: value
            .get("app_id")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        pid: value
            .get("pid")
            .and_then(serde_json::Value::as_i64)
            .and_then(|pid| i32::try_from(pid).ok()),
        process_group: value
            .get("process_group")
            .and_then(serde_json::Value::as_i64)
            .and_then(|pid| i32::try_from(pid).ok()),
        workspace_id: value.get("workspace").and_then(serde_json::Value::as_u64),
        is_focused: value
            .get("focused")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        minimized: value
            .get("minimized")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        maximized: value
            .get("maximized")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_compositor_window_metadata() {
        let window = parse_window(&serde_json::json!({
            "id": 42,
            "title": "Browser",
            "app_id": "org.example.Browser",
            "workspace": 2,
            "focused": true,
            "minimized": false,
            "maximized": true
        }))
        .unwrap();
        assert_eq!(window.id, 42);
        assert_eq!(window.title, "Browser");
        assert_eq!(window.app_id, "org.example.Browser");
        assert_eq!(window.workspace_id, Some(2));
        assert!(window.is_focused);
        assert!(!window.minimized);
        assert!(window.maximized);
        assert_eq!(window.pid, None);
    }

    #[test]
    fn rejects_window_entries_without_an_id() {
        assert!(parse_window(&serde_json::json!({ "title": "orphan" })).is_none());
    }
}
