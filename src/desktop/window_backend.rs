//! Window-management API owned by Terminal.
//!
//! There is deliberately no host-compositor adapter here. Native application
//! windows will be populated by Terminal's Smithay compositor and exposed to
//! the shell through its local control protocol. Until that connection exists,
//! the desktop reports that no Terminal-managed windows are available.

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
pub struct WindowBackend;

impl WindowBackend {
    pub fn windows(&self) -> &[ExternalWindow] {
        &[]
    }

    pub fn error(&self) -> Option<&str> {
        None
    }

    pub fn backend_name(&self) -> &'static str {
        "Terminal compositor (not connected)"
    }

    pub fn available(&self) -> bool {
        false
    }

    pub fn refresh_if_due(&mut self) {}

    pub fn refresh_now(&mut self) {}

    pub fn focus(&self, _id: u64) -> Result<(), String> {
        Err(no_backend_error())
    }

    pub fn close(&self, _id: u64) -> Result<(), String> {
        Err(no_backend_error())
    }

    pub fn toggle_fullscreen(&self, _id: u64) -> Result<(), String> {
        Err(no_backend_error())
    }

    pub fn move_to_workspace(&self, _id: u64, _workspace: usize) -> Result<(), String> {
        Err(no_backend_error())
    }
}

fn no_backend_error() -> String {
    "Terminal's compositor control channel is not connected yet".to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_host_compositor_is_used_as_a_fallback() {
        let mut backend = WindowBackend;
        assert!(!backend.available());
        assert!(backend.windows().is_empty());
        assert_eq!(
            backend.backend_name(),
            "Terminal compositor (not connected)"
        );
        assert!(backend.focus(1).unwrap_err().contains("not connected"));
        backend.refresh_if_due();
        backend.refresh_now();
    }
}
