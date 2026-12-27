use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use eframe::egui::{self, Align, Align2, Color32, Id, Layout, RichText, Vec2};

mod app_registry;
mod compositor_client;
mod terminal_view;
mod window_backend;
use app_registry::{AppCategory, AppRegistry, AppStatus};
use terminal_view::TerminalPane;
use window_backend::WindowBackend;

const BG: Color32 = Color32::from_rgb(14, 17, 24);
const SIDEBAR: Color32 = Color32::from_rgb(18, 22, 30);
const SURFACE: Color32 = Color32::from_rgb(25, 31, 42);
const RAISED: Color32 = Color32::from_rgb(32, 40, 53);
const BORDER: Color32 = Color32::from_rgb(47, 57, 73);
const TEXT: Color32 = Color32::from_rgb(231, 236, 245);
const MUTED: Color32 = Color32::from_rgb(143, 155, 176);
const ACCENT: Color32 = Color32::from_rgb(151, 190, 255);
const GREEN: Color32 = Color32::from_rgb(166, 214, 170);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopApp {
    Terminal,
    Files,
    Steam,
}

impl DesktopApp {
    pub fn title(self) -> &'static str {
        match self {
            Self::Terminal => "Terminal",
            Self::Files => "Files",
            Self::Steam => "Steam",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Terminal => ">_",
            Self::Files => "▤",
            Self::Steam => "S",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Terminal => "A home for oursh and terminal sessions.",
            Self::Files => "Browse files with Yazi in a managed terminal session.",
            Self::Steam => "Launch Steam as an external graphical application.",
        }
    }
}

#[derive(Clone, Debug)]
pub struct DesktopWindow {
    pub id: u64,
    pub app: DesktopApp,
    pub open: bool,
    pub minimized: bool,
    pub workspace: usize,
}

#[derive(Default, Debug)]
pub struct WindowManager {
    windows: Vec<DesktopWindow>,
    next_id: u64,
    active_window: Option<u64>,
}

impl WindowManager {
    pub fn open(&mut self, app: DesktopApp) -> u64 {
        self.open_on_workspace(app, 1)
    }

    pub fn open_on_workspace(&mut self, app: DesktopApp, workspace: usize) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.windows.push(DesktopWindow {
            id,
            app,
            open: true,
            minimized: false,
            workspace,
        });
        self.active_window = Some(id);
        id
    }

    pub fn move_to_workspace(&mut self, id: u64, workspace: usize) {
        if let Some(window) = self.windows.iter_mut().find(|window| window.id == id) {
            window.workspace = workspace;
        }
    }

    pub fn minimize(&mut self, id: u64) {
        if let Some(window) = self.windows.iter_mut().find(|window| window.id == id) {
            window.minimized = true;
        }
        if self.active_window == Some(id) {
            self.active_window = self
                .windows
                .iter()
                .rev()
                .find(|window| window.open && !window.minimized)
                .map(|window| window.id);
        }
    }

    pub fn restore(&mut self, id: u64) {
        if let Some(window) = self.windows.iter_mut().find(|window| window.id == id) {
            window.minimized = false;
            self.active_window = Some(id);
        }
    }

    pub fn focus(&mut self, id: u64) {
        if self
            .windows
            .iter()
            .any(|window| window.id == id && window.open && !window.minimized)
        {
            self.active_window = Some(id);
        }
    }

    pub fn close(&mut self, id: u64) {
        self.windows.retain(|window| window.id != id);
        if self.active_window == Some(id) {
            self.active_window = self
                .windows
                .iter()
                .rev()
                .find(|window| !window.minimized)
                .map(|window| window.id);
        }
    }

    pub fn windows(&self) -> &[DesktopWindow] {
        &self.windows
    }

    pub fn windows_mut(&mut self) -> &mut [DesktopWindow] {
        &mut self.windows
    }

    pub fn active_window(&self) -> Option<u64> {
        self.active_window
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Home,
    Apps,
    Workspaces,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum DashboardWidget {
    Workspace,
    Windows,
    System,
}

impl DashboardWidget {
    fn key(self) -> &'static str {
        match self {
            Self::Workspace => "workspace",
            Self::Windows => "windows",
            Self::System => "system",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Workspace => "Workspace overview",
            Self::Windows => "Open windows",
            Self::System => "System status",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "workspace" => Some(Self::Workspace),
            "windows" => Some(Self::Windows),
            "system" => Some(Self::System),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct DashboardPreferences {
    workspace: bool,
    windows: bool,
    system: bool,
    order: [DashboardWidget; 3],
}

impl DashboardPreferences {
    fn visible(&self, widget: DashboardWidget) -> bool {
        match widget {
            DashboardWidget::Workspace => self.workspace,
            DashboardWidget::Windows => self.windows,
            DashboardWidget::System => self.system,
        }
    }

    fn visible_mut(&mut self, widget: DashboardWidget) -> &mut bool {
        match widget {
            DashboardWidget::Workspace => &mut self.workspace,
            DashboardWidget::Windows => &mut self.windows,
            DashboardWidget::System => &mut self.system,
        }
    }
}

impl Default for DashboardPreferences {
    fn default() -> Self {
        Self {
            workspace: true,
            windows: true,
            system: true,
            order: [
                DashboardWidget::Workspace,
                DashboardWidget::Windows,
                DashboardWidget::System,
            ],
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct DesktopSettings {
    workspace_count: usize,
    active_workspace: usize,
    dashboard: DashboardPreferences,
}

impl Default for DesktopSettings {
    fn default() -> Self {
        Self {
            workspace_count: 4,
            active_workspace: 1,
            dashboard: DashboardPreferences::default(),
        }
    }
}

impl DesktopSettings {
    fn path() -> PathBuf {
        let config_root = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .unwrap_or_else(|| PathBuf::from(".").join(".config"));
        config_root.join("terminal-desktop").join("settings.conf")
    }

    fn load(path: &PathBuf) -> Self {
        let Ok(contents) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut settings = Self::default();
        for line in contents.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match key.trim() {
                "workspace_count" => {
                    if let Ok(count) = value.trim().parse::<usize>() {
                        settings.workspace_count = count.clamp(2, 8);
                    }
                }
                "active_workspace" => {
                    if let Ok(workspace) = value.trim().parse::<usize>() {
                        settings.active_workspace = workspace.max(1);
                    }
                }
                "dashboard_workspace" => {
                    settings.dashboard.workspace = value.trim() == "true";
                }
                "dashboard_windows" => {
                    settings.dashboard.windows = value.trim() == "true";
                }
                "dashboard_system" => {
                    settings.dashboard.system = value.trim() == "true";
                }
                "dashboard_order" => {
                    let parsed = value
                        .trim()
                        .split(',')
                        .filter_map(DashboardWidget::parse)
                        .collect::<Vec<_>>();
                    if parsed.len() == 3
                        && parsed
                            .iter()
                            .copied()
                            .collect::<std::collections::HashSet<_>>()
                            .len()
                            == 3
                    {
                        settings.dashboard.order = [parsed[0], parsed[1], parsed[2]];
                    }
                }
                _ => {}
            }
        }
        settings.active_workspace = settings.active_workspace.min(settings.workspace_count);
        settings
    }

    fn save(&self, path: &PathBuf) -> std::io::Result<()> {
        let parent = path.parent().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "settings path has no parent",
            )
        })?;
        fs::create_dir_all(parent)?;
        let temporary = path.with_extension("conf.tmp");
        let contents = format!(
            "workspace_count={}\nactive_workspace={}\ndashboard_workspace={}\ndashboard_windows={}\ndashboard_system={}\ndashboard_order={},{},{}\n",
            self.workspace_count,
            self.active_workspace,
            self.dashboard.workspace,
            self.dashboard.windows,
            self.dashboard.system,
            self.dashboard.order[0].key(),
            self.dashboard.order[1].key(),
            self.dashboard.order[2].key(),
        );
        fs::write(&temporary, contents)?;
        fs::rename(temporary, path)
    }
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Home => "Your workspace",
            Self::Apps => "Applications",
            Self::Workspaces => "Workspaces",
            Self::Settings => "Desktop settings",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Home => "⌂",
            Self::Apps => "▦",
            Self::Workspaces => "▤",
            Self::Settings => "⚙",
        }
    }
}

pub struct TerminalDesktop {
    page: Page,
    window_manager: WindowManager,
    launcher_open: bool,
    launcher_query: String,
    launcher_selection: usize,
    active_workspace: usize,
    workspace_count: usize,
    dashboard: DashboardPreferences,
    settings_path: PathBuf,
    terminal_sessions: HashMap<u64, TerminalPane>,
    terminal_errors: HashMap<u64, String>,
    terminal_app_windows: HashMap<String, u64>,
    app_registry: AppRegistry,
    category_filter: Option<AppCategory>,
    app_query: String,
    discovery_errors: Vec<String>,
    window_backend: WindowBackend,
}

impl TerminalDesktop {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = BG;
        visuals.window_fill = SURFACE;
        visuals.extreme_bg_color = Color32::from_rgb(10, 13, 19);
        visuals.widgets.noninteractive.bg_fill = SURFACE;
        visuals.widgets.inactive.bg_fill = RAISED;
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(43, 55, 73);
        visuals.widgets.active.bg_fill = Color32::from_rgb(52, 69, 91);
        visuals.selection.bg_fill = Color32::from_rgb(53, 76, 105);
        cc.egui_ctx.set_visuals(visuals);

        let settings_path = DesktopSettings::path();
        let settings = DesktopSettings::load(&settings_path);

        Self {
            page: Page::Home,
            window_manager: WindowManager::default(),
            launcher_open: false,
            launcher_query: String::new(),
            launcher_selection: 0,
            active_workspace: settings.active_workspace,
            workspace_count: settings.workspace_count,
            dashboard: settings.dashboard,
            settings_path,
            terminal_sessions: HashMap::new(),
            terminal_errors: HashMap::new(),
            terminal_app_windows: HashMap::new(),
            app_registry: AppRegistry::new(),
            category_filter: None,
            app_query: String::new(),
            discovery_errors: Vec::new(),
            window_backend: WindowBackend::default(),
        }
    }

    fn save_settings(&mut self) {
        let settings = DesktopSettings {
            workspace_count: self.workspace_count,
            active_workspace: self.active_workspace,
            dashboard: self.dashboard,
        };
        if let Err(error) = settings.save(&self.settings_path) {
            self.discovery_errors
                .push(format!("Could not save desktop settings: {error}"));
        }
    }

    fn show_launcher(&mut self) {
        self.refresh_applications();
        self.launcher_open = true;
    }

    fn refresh_applications(&mut self) {
        self.app_registry.refresh();
    }

    fn launch_discovered_app(&mut self, id: &str) {
        let app = self
            .app_registry
            .apps()
            .iter()
            .find(|app| app.id == id)
            .cloned();
        let Some(app) = app else {
            self.discovery_errors
                .push(format!("{id}: application is no longer installed"));
            self.launcher_open = false;
            return;
        };

        if app.terminal {
            let window_id = self
                .window_manager
                .open_on_workspace(DesktopApp::Terminal, self.active_workspace);
            let args = app.args.iter().map(String::as_str).collect::<Vec<_>>();
            match TerminalPane::new_command(&app.executable, &args) {
                Ok(pane) => {
                    self.terminal_sessions.insert(window_id, pane);
                    self.terminal_app_windows.insert(app.id.clone(), window_id);
                }
                Err(error) => {
                    self.terminal_errors.insert(window_id, error.to_string());
                }
            }
        } else if let Err(error) = self.app_registry.launch(id) {
            self.discovery_errors.push(format!("{id}: {error}"));
        } else {
            if let Err(error) = self.window_backend.set_workspace(self.active_workspace) {
                self.discovery_errors.push(error);
            }
            self.window_backend.refresh_now();
        }
        self.launcher_open = false;
    }

    fn open_app(&mut self, app: DesktopApp) {
        // External GUI applications belong to the system compositor, not to a
        // fake internal egui window. They still share the registry supervisor.
        if app == DesktopApp::Steam {
            let installed_steam = self
                .app_registry
                .apps()
                .iter()
                .find(|installed| installed.name.eq_ignore_ascii_case("steam"))
                .or_else(|| {
                    self.app_registry.apps().iter().find(|installed| {
                        installed
                            .id
                            .to_ascii_lowercase()
                            .contains("com.valvesoftware.steam")
                    })
                })
                .map(|installed| installed.id.clone());
            if let Some(id) = installed_steam {
                self.launch_discovered_app(&id);
            } else if let Err(error) =
                self.app_registry
                    .launch_command("builtin:steam", "steam", &[])
            {
                self.discovery_errors.push(format!("Steam: {error}"));
            } else {
                if let Err(error) = self.window_backend.set_workspace(self.active_workspace) {
                    self.discovery_errors.push(error);
                }
                self.window_backend.refresh_now();
            }
            self.launcher_open = false;
            return;
        }

        let id = self
            .window_manager
            .open_on_workspace(app, self.active_workspace);

        let session = match app {
            DesktopApp::Terminal => Some(TerminalPane::new()),
            DesktopApp::Files => Some(TerminalPane::new_command("yazi", &[])),
            DesktopApp::Steam => None,
        };
        if let Some(session) = session {
            match session {
                Ok(pane) => {
                    self.terminal_sessions.insert(id, pane);
                }
                Err(error) => {
                    self.terminal_errors.insert(id, error.to_string());
                }
            }
        }
        self.launcher_open = false;
    }

    fn topbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            ui.label(
                RichText::new("┌─ [ TERMINAL DESKTOP ]")
                    .monospace()
                    .color(ACCENT),
            );
            ui.add_space(12.0);
            for workspace in 1..=self.workspace_count {
                let label = format!(
                    "[{workspace}: {}]",
                    match workspace {
                        1 => "Main",
                        2 => "Web",
                        3 => "Code",
                        _ => "Misc",
                    }
                );
                let text =
                    RichText::new(label)
                        .monospace()
                        .color(if workspace == self.active_workspace {
                            TEXT
                        } else {
                            MUTED
                        });
                if ui
                    .selectable_label(workspace == self.active_workspace, text)
                    .clicked()
                {
                    self.active_workspace = workspace;
                    self.save_settings();
                    if self.window_backend.available() {
                        if let Err(error) = self.window_backend.set_workspace(workspace) {
                            self.discovery_errors.push(error);
                        }
                        self.window_backend.refresh_now();
                    }
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("[ × ]").clicked() {
                    self.show_launcher();
                }
                ui.label(
                    RichText::new("Ctrl+Space: Apps")
                        .monospace()
                        .size(11.0)
                        .color(MUTED),
                );
            });
        });
        ui.label(
            RichText::new(format!("└{}", "─".repeat(110)))
                .monospace()
                .color(BORDER),
        );
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        egui::Frame::new()
            .fill(SIDEBAR)
            .stroke(egui::Stroke::new(1.0, BORDER))
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.set_min_width(58.0);
                ui.vertical_centered(|ui| {
                    ui.add_space(8.0);
                    for (page, label) in [
                        (Page::Home, "Home"),
                        (Page::Apps, "Apps"),
                        (Page::Workspaces, "Workspaces"),
                        (Page::Settings, "Settings"),
                    ] {
                        let color = if self.page == page { ACCENT } else { MUTED };
                        let button =
                            egui::Button::new(RichText::new(page.icon()).size(23.0).color(color))
                                .fill(if self.page == page { RAISED } else { SIDEBAR })
                                .min_size(Vec2::new(46.0, 46.0));
                        if ui.add(button).on_hover_text(label).clicked() {
                            self.page = page;
                        }
                        ui.add_space(7.0);
                    }
                    ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("＋").size(24.0).color(GREEN))
                                    .fill(SURFACE)
                                    .min_size(Vec2::new(46.0, 46.0)),
                            )
                            .on_hover_text("Open application launcher")
                            .clicked()
                        {
                            self.show_launcher();
                        }
                    });
                });
            });
    }

    fn dock(&mut self, ui: &mut egui::Ui) {
        egui::Frame::new()
            .fill(SIDEBAR)
            .stroke(egui::Stroke::new(1.0, BORDER))
            .corner_radius(egui::CornerRadius::same(16))
            .inner_margin(egui::Margin::symmetric(14, 8))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    for app in [DesktopApp::Terminal, DesktopApp::Files, DesktopApp::Steam] {
                        let button =
                            egui::Button::new(RichText::new(app.icon()).size(22.0).color(TEXT))
                                .fill(SURFACE)
                                .min_size(Vec2::new(52.0, 46.0));
                        if ui.add(button).on_hover_text(app.title()).clicked() {
                            self.open_app(app);
                        }
                        ui.add_space(6.0);
                    }
                });
            });
    }

    fn workspace(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading(RichText::new(self.page.title()).size(25.0).color(TEXT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!(
                        "WORKSPACE {:02} / {:02}",
                        self.active_workspace, self.workspace_count
                    ))
                    .size(11.0)
                    .color(MUTED),
                );
            });
        });
        ui.add_space(18.0);

        match self.page {
            Page::Home => {}
            Page::Apps => {
                self.apps_page(ui);
                return;
            }
            Page::Workspaces => {
                self.workspaces_page(ui);
                return;
            }
            Page::Settings => {
                self.settings_page(ui);
                return;
            }
        }

        egui::Frame::new()
            .fill(SURFACE)
            .stroke(egui::Stroke::new(1.0, BORDER))
            .corner_radius(egui::CornerRadius::same(18))
            .inner_margin(egui::Margin::same(24))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("A workspace built around your apps")
                                .size(22.0)
                                .strong()
                                .color(TEXT),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("One shell, one visual environment, and room to grow.")
                                .size(14.0)
                                .color(MUTED),
                        );
                        ui.add_space(18.0);
                        if ui.button("＋  Open app launcher").clicked() {
                            self.show_launcher();
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new("◈").size(72.0).color(ACCENT));
                    });
                });
            });

        ui.add_space(24.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("PINNED APPLICATIONS")
                    .size(11.0)
                    .strong()
                    .color(MUTED),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("View all").clicked() {
                    self.page = Page::Apps;
                }
            });
        });
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            for app in [DesktopApp::Terminal, DesktopApp::Files, DesktopApp::Steam] {
                egui::Frame::new()
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.0, BORDER))
                    .corner_radius(egui::CornerRadius::same(14))
                    .inner_margin(egui::Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_min_width(190.0);
                        ui.set_min_height(100.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(app.icon()).size(25.0).color(ACCENT));
                            ui.vertical(|ui| {
                                ui.label(RichText::new(app.title()).strong().color(TEXT));
                                ui.label(RichText::new(app.description()).size(11.0).color(MUTED));
                            });
                        });
                        ui.add_space(8.0);
                        if ui.button("Open window  ↗").clicked() {
                            self.open_app(app);
                        }
                    });
            }
        });

        let favorite_apps = self.app_registry.favorites().cloned().collect::<Vec<_>>();
        if !favorite_apps.is_empty() {
            ui.add_space(22.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("YOUR FAVORITES")
                        .size(11.0)
                        .strong()
                        .color(MUTED),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("Manage apps").clicked() {
                        self.page = Page::Apps;
                    }
                });
            });
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                for app in favorite_apps {
                    egui::Frame::new()
                        .fill(SURFACE)
                        .stroke(egui::Stroke::new(1.0, BORDER))
                        .corner_radius(egui::CornerRadius::same(12))
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_min_width(170.0);
                            ui.label(
                                RichText::new(app.icon.as_deref().unwrap_or("◇"))
                                    .size(22.0)
                                    .color(ACCENT),
                            );
                            ui.label(RichText::new(&app.name).strong().color(TEXT));
                            if !app.comment.is_empty() {
                                ui.label(RichText::new(&app.comment).size(10.0).color(MUTED));
                            }
                            if ui.button("Launch ↗").clicked() {
                                self.launch_discovered_app(&app.id);
                            }
                        });
                }
            });
        }

        ui.add_space(22.0);
        ui.label(
            RichText::new("WINDOW MANAGER")
                .size(11.0)
                .strong()
                .color(MUTED),
        );
        ui.add_space(8.0);
        egui::Frame::new()
            .fill(SURFACE)
            .stroke(egui::Stroke::new(1.0, BORDER))
            .corner_radius(egui::CornerRadius::same(12))
            .inner_margin(egui::Margin::same(14))
            .show(ui, |ui| {
                let open_count = self.window_manager.windows().len();
                let minimized_count = self
                    .window_manager
                    .windows()
                    .iter()
                    .filter(|window| window.minimized)
                    .count();
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{open_count} open windows")).color(TEXT));
                    ui.label(RichText::new(format!("· {minimized_count} minimized")).color(MUTED));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("＋  New terminal window").clicked() {
                            self.open_app(DesktopApp::Terminal);
                        }
                    });
                });
                let minimized = self
                    .window_manager
                    .windows()
                    .iter()
                    .filter(|window| window.minimized)
                    .map(|window| (window.id, window.app.title()))
                    .collect::<Vec<_>>();
                ui.horizontal_wrapped(|ui| {
                    for (id, title) in minimized {
                        if ui.small_button(format!("Restore {title}")).clicked() {
                            self.window_manager.restore(id);
                        }
                    }
                });
            });
    }

    fn apps_page(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Built-in applications")
                    .size(14.0)
                    .color(MUTED),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("↻ Refresh installed apps").clicked() {
                    self.refresh_applications();
                }
            });
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Search installed apps").color(MUTED));
            ui.add(
                egui::TextEdit::singleline(&mut self.app_query)
                    .hint_text("Name, description, keyword…")
                    .desired_width(280.0),
            );
        });
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            for app in [DesktopApp::Terminal, DesktopApp::Files, DesktopApp::Steam] {
                egui::Frame::new()
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.0, BORDER))
                    .corner_radius(egui::CornerRadius::same(14))
                    .inner_margin(egui::Margin::same(18))
                    .show(ui, |ui| {
                        ui.set_min_size(Vec2::new(210.0, 130.0));
                        ui.label(RichText::new(app.icon()).size(30.0).color(ACCENT));
                        ui.label(RichText::new(app.title()).strong().color(TEXT));
                        ui.label(RichText::new(app.description()).size(11.0).color(MUTED));
                        ui.add_space(8.0);
                        if ui.button("Open application").clicked() {
                            self.open_app(app);
                        }
                    });
            }
        });

        ui.add_space(22.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "Installed applications ({})",
                    self.app_registry.apps().len()
                ))
                .size(14.0)
                .color(MUTED),
            );
            egui::ComboBox::from_id_salt("installed-app-category")
                .selected_text(
                    self.category_filter
                        .map(AppCategory::label)
                        .unwrap_or("All categories"),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.category_filter, None, "All categories");
                    for category in [
                        AppCategory::Development,
                        AppCategory::Game,
                        AppCategory::Graphics,
                        AppCategory::Network,
                        AppCategory::Office,
                        AppCategory::AudioVideo,
                        AppCategory::Education,
                        AppCategory::System,
                        AppCategory::Utility,
                        AppCategory::Other,
                    ] {
                        ui.selectable_value(
                            &mut self.category_filter,
                            Some(category),
                            category.label(),
                        );
                    }
                });
        });
        ui.add_space(12.0);
        let apps = self
            .app_registry
            .apps()
            .iter()
            .filter(|app| {
                self.category_filter
                    .is_none_or(|category| app.category == category)
                    && app.matches(&self.app_query)
            })
            .cloned()
            .collect::<Vec<_>>();
        let mut apps = apps;
        apps.sort_by_key(|app| !self.app_registry.is_favorite(&app.id));
        if apps.is_empty() {
            ui.label(
                RichText::new(if self.app_query.is_empty() {
                    "No applications in this category."
                } else {
                    "No installed applications match your search."
                })
                .color(MUTED),
            );
        }
        ui.horizontal_wrapped(|ui| {
            for app in apps {
                let favorite = self.app_registry.is_favorite(&app.id);
                let has_native_window = self.window_backend.windows().iter().any(|window| {
                    self.app_registry
                        .app_for_window(window.process_group, &window.app_id)
                        .as_deref()
                        == Some(app.id.as_str())
                });
                let status = if has_native_window {
                    AppStatus::Running
                } else if self.terminal_app_windows.contains_key(&app.id) {
                    AppStatus::InTerminal
                } else {
                    self.app_registry.status(&app.id)
                };
                egui::Frame::new()
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.0, BORDER))
                    .corner_radius(egui::CornerRadius::same(12))
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_min_width(190.0);
                        ui.set_min_height(122.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(app.icon.as_deref().unwrap_or("◇"))
                                    .size(20.0)
                                    .color(ACCENT),
                            );
                            ui.label(RichText::new(app.category.label()).size(10.0).color(MUTED));
                            if ui
                                .small_button(if favorite { "★" } else { "☆" })
                                .on_hover_text("Toggle favorite")
                                .clicked()
                            {
                                if let Err(error) =
                                    self.app_registry.set_favorite(&app.id, !favorite)
                                {
                                    self.discovery_errors.push(error.to_string());
                                }
                            }
                        });
                        ui.label(RichText::new(&app.name).strong().color(TEXT));
                        if !app.comment.is_empty() {
                            ui.label(RichText::new(&app.comment).size(10.0).color(MUTED));
                        }
                        ui.label(RichText::new(status.label()).size(9.0).color(
                            if matches!(status, AppStatus::Running | AppStatus::InTerminal) {
                                GREEN
                            } else {
                                MUTED
                            },
                        ));
                        if ui.button("Launch ↗").clicked() {
                            self.launch_discovered_app(&app.id);
                        }
                    });
            }
        });
        for error in &self.discovery_errors {
            ui.colored_label(Color32::LIGHT_RED, error);
        }
    }

    fn workspaces_page(&mut self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new("Keep different tasks in separate spaces.")
                .size(14.0)
                .color(MUTED),
        );
        ui.add_space(16.0);
        ui.horizontal_wrapped(|ui| {
            for workspace in 1..=self.workspace_count {
                let selected = workspace == self.active_workspace;
                egui::Frame::new()
                    .fill(if selected { RAISED } else { SURFACE })
                    .stroke(egui::Stroke::new(
                        if selected { 2.0 } else { 1.0 },
                        if selected { ACCENT } else { BORDER },
                    ))
                    .corner_radius(egui::CornerRadius::same(14))
                    .inner_margin(egui::Margin::same(18))
                    .show(ui, |ui| {
                        ui.set_min_size(Vec2::new(170.0, 94.0));
                        ui.label(
                            RichText::new(format!("SPACE 0{workspace}"))
                                .size(11.0)
                                .strong()
                                .color(MUTED),
                        );
                        ui.label(
                            RichText::new(if selected {
                                "Current workspace"
                            } else {
                                "Workspace"
                            })
                            .size(16.0)
                            .strong()
                            .color(TEXT),
                        );
                        let count = self
                            .window_manager
                            .windows()
                            .iter()
                            .filter(|window| window.workspace == workspace)
                            .count();
                        ui.label(
                            RichText::new(format!("{count} windows"))
                                .size(11.0)
                                .color(MUTED),
                        );
                        if !selected && ui.button("Switch here").clicked() {
                            self.active_workspace = workspace;
                        }
                    });
            }
        });
        ui.add_space(24.0);
        ui.label(
            RichText::new("WINDOW ASSIGNMENTS")
                .size(11.0)
                .strong()
                .color(MUTED),
        );
        ui.add_space(8.0);
        let windows = self
            .window_manager
            .windows()
            .iter()
            .map(|window| (window.id, window.app, window.workspace, window.minimized))
            .collect::<Vec<_>>();
        for (id, app, current_workspace, minimized) in windows {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{}  {}", app.icon(), app.title())).color(TEXT));
                if minimized {
                    ui.label(RichText::new("MINIMIZED").size(10.0).color(MUTED));
                }
                egui::ComboBox::from_id_salt(("window-workspace", id))
                    .selected_text(format!("Workspace {current_workspace}"))
                    .show_ui(ui, |ui| {
                        for workspace in 1..=self.workspace_count {
                            if ui
                                .selectable_value(
                                    &mut self
                                        .window_manager
                                        .windows_mut()
                                        .iter_mut()
                                        .find(|window| window.id == id)
                                        .expect("window exists")
                                        .workspace,
                                    workspace,
                                    format!("Workspace {workspace}"),
                                )
                                .clicked()
                                && workspace == self.active_workspace
                            {
                                self.window_manager.restore(id);
                            }
                        }
                    });
            });
        }
        ui.add_space(24.0);
        ui.label(
            RichText::new("TERMINAL-MANAGED WINDOWS")
                .size(11.0)
                .strong()
                .color(MUTED),
        );
        ui.add_space(8.0);
        if !self.window_backend.available() {
            ui.label(
                RichText::new(
                    "Terminal's compositor is not running yet. Launch a graphical app to start it.",
                )
                .color(MUTED),
            );
        } else if let Some(error) = self.window_backend.error() {
            ui.colored_label(Color32::LIGHT_RED, error);
        } else if self.window_backend.windows().is_empty() {
            ui.label(
                RichText::new(
                    "No Terminal-managed windows are currently reported to the desktop shell.",
                )
                .color(MUTED),
            );
        } else {
            let external_windows = self.window_backend.windows().to_vec();
            for window in external_windows {
                let managed_app = self
                    .app_registry
                    .app_for_window(window.process_group, &window.app_id);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&window.title).strong().color(TEXT));
                        let owner = managed_app.as_deref().unwrap_or(&window.app_id);
                        ui.label(
                            RichText::new(format!(
                                "{} · window {}{}",
                                owner,
                                window.id,
                                window
                                    .workspace_id
                                    .map(|workspace| format!(" · workspace id {workspace}"))
                                    .unwrap_or_default()
                            ))
                            .size(10.0)
                            .color(MUTED),
                        );
                        if managed_app.is_some() {
                            ui.label(
                                RichText::new("LAUNCHED BY TERMINAL DESKTOP")
                                    .size(9.0)
                                    .color(GREEN),
                            );
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("Close").clicked() {
                            if let Err(error) = self.window_backend.close(window.id) {
                                self.discovery_errors.push(error);
                            }
                            self.window_backend.refresh_now();
                        }
                        if ui.small_button("Fullscreen").clicked() {
                            if let Err(error) = self.window_backend.toggle_fullscreen(window.id) {
                                self.discovery_errors.push(error);
                            }
                            self.window_backend.refresh_now();
                        }
                        if ui
                            .small_button(if window.maximized {
                                "Unmaximize"
                            } else {
                                "Maximize"
                            })
                            .clicked()
                        {
                            if let Err(error) = self.window_backend.toggle_maximize(window.id) {
                                self.discovery_errors.push(error);
                            }
                            self.window_backend.refresh_now();
                        }
                        if window.minimized {
                            if ui.small_button("Restore").clicked() {
                                if let Err(error) = self.window_backend.restore(window.id) {
                                    self.discovery_errors.push(error);
                                }
                                self.window_backend.refresh_now();
                            }
                        } else {
                            if ui.small_button("Minimize").clicked() {
                                if let Err(error) = self.window_backend.minimize(window.id) {
                                    self.discovery_errors.push(error);
                                }
                                self.window_backend.refresh_now();
                            }
                            if ui.small_button("Focus").clicked() {
                                if let Err(error) = self.window_backend.focus(window.id) {
                                    self.discovery_errors.push(error);
                                }
                                self.window_backend.refresh_now();
                            }
                        }
                        ui.menu_button("Move to", |ui| {
                            for workspace in 1..=self.workspace_count {
                                if ui.button(format!("Workspace {workspace}")).clicked() {
                                    if let Err(error) =
                                        self.window_backend.move_to_workspace(window.id, workspace)
                                    {
                                        self.discovery_errors.push(error);
                                    }
                                    self.window_backend.refresh_now();
                                    ui.close();
                                }
                            }
                        });
                        if window.is_focused {
                            ui.label(RichText::new("FOCUSED").size(9.0).color(GREEN));
                        }
                    });
                });
                ui.separator();
            }
            ui.label(
                RichText::new(
                    "These are native Wayland windows owned and managed by Terminal's compositor.",
                )
                .size(10.0)
                .color(MUTED),
            );
        }
    }

    fn settings_page(&mut self, ui: &mut egui::Ui) {
        let previous_settings = DesktopSettings {
            workspace_count: self.workspace_count,
            active_workspace: self.active_workspace,
            dashboard: self.dashboard,
        };
        ui.label(
            RichText::new("Configure the current desktop prototype.")
                .size(14.0)
                .color(MUTED),
        );
        ui.add_space(16.0);
        egui::Frame::new()
            .fill(SURFACE)
            .stroke(egui::Stroke::new(1.0, BORDER))
            .corner_radius(egui::CornerRadius::same(14))
            .inner_margin(egui::Margin::same(18))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Workspace behavior")
                        .size(17.0)
                        .strong()
                        .color(TEXT),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Number of workspaces").color(MUTED));
                    ui.add(egui::Slider::new(&mut self.workspace_count, 2..=8).show_value(true));
                });
                self.active_workspace = self.active_workspace.min(self.workspace_count);
                ui.add_space(18.0);
                ui.label(
                    RichText::new("Dashboard widgets")
                        .size(17.0)
                        .strong()
                        .color(TEXT),
                );
                ui.label(
                    RichText::new(
                        "Choose which terminal-style panels appear on the desktop background.",
                    )
                    .size(12.0)
                    .color(MUTED),
                );
                ui.add_space(8.0);
                let mut reordered = None;
                for index in 0..self.dashboard.order.len() {
                    let widget = self.dashboard.order[index];
                    ui.horizontal(|ui| {
                        ui.checkbox(self.dashboard.visible_mut(widget), widget.label());
                        if ui.small_button("↑").clicked() && index > 0 {
                            reordered = Some((index, index - 1));
                        }
                        if ui.small_button("↓").clicked() && index + 1 < self.dashboard.order.len() {
                            reordered = Some((index, index + 1));
                        }
                    });
                }
                if let Some((from, to)) = reordered {
                    self.dashboard.order.swap(from, to);
                }
                ui.label(
                    RichText::new("Toggle panels and use the arrows to change their order. Changes save automatically.")
                        .size(10.0)
                        .color(MUTED),
                );
                ui.add_space(18.0);
                ui.label(
                    RichText::new("Keyboard shortcuts")
                        .size(17.0)
                        .strong()
                        .color(TEXT),
                );
                for (shortcut, action) in [
                    ("Ctrl + Space", "Open application launcher"),
                    ("↑ / ↓, Enter", "Navigate and launch in the app launcher"),
                    ("Ctrl + Alt + ← / →", "Switch workspace"),
                    ("Esc", "Close launcher"),
                ] {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(shortcut).monospace().color(ACCENT));
                        ui.label(RichText::new(action).color(MUTED));
                    });
                }
                ui.add_space(18.0);
                ui.label(
                    RichText::new("Development session")
                        .size(17.0)
                        .strong()
                        .color(TEXT),
                );
                ui.label(
                    RichText::new("Terminal Desktop runs as a regular application. It does not change your login session, install a compositor, or configure autostart. Host window integration is temporary development scaffolding; the final environment will own its lightweight window manager.")
                        .color(MUTED),
                );
            });
        let current_settings = DesktopSettings {
            workspace_count: self.workspace_count,
            active_workspace: self.active_workspace,
            dashboard: self.dashboard,
        };
        if current_settings.workspace_count != previous_settings.workspace_count
            || current_settings.active_workspace != previous_settings.active_workspace
            || current_settings.dashboard.workspace != previous_settings.dashboard.workspace
            || current_settings.dashboard.windows != previous_settings.dashboard.windows
            || current_settings.dashboard.system != previous_settings.dashboard.system
            || current_settings.dashboard.order != previous_settings.dashboard.order
        {
            self.save_settings();
        }
    }

    fn dashboard_widgets(&mut self, ui: &mut egui::Ui) {
        let local_windows = self
            .window_manager
            .windows()
            .iter()
            .filter(|window| window.workspace == self.active_workspace && !window.minimized)
            .count();
        let compositor_windows = self.window_backend.windows();
        let compositor_status = if self.window_backend.available() {
            "ONLINE"
        } else {
            "WAITING FOR APP"
        };
        let installed_apps = self.app_registry.apps().len();

        let visible_widgets = self
            .dashboard
            .order
            .into_iter()
            .filter(|widget| self.dashboard.visible(*widget))
            .collect::<Vec<_>>();

        ui.columns(visible_widgets.len().max(1), |columns| {
            if self.dashboard.workspace {
                egui::Frame::new()
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.0, BORDER))
                    .inner_margin(egui::Margin::same(12))
                    .show(
                        &mut columns[visible_widgets
                            .iter()
                            .position(|widget| *widget == DashboardWidget::Workspace)
                            .unwrap_or(0)],
                        |ui| {
                        ui.label(
                            RichText::new("┌─ WORKSPACE")
                                .monospace()
                                .strong()
                                .color(ACCENT),
                        );
                        ui.add_space(8.0);
                        for workspace in 1..=self.workspace_count {
                            let name = match workspace {
                                1 => "MAIN",
                                2 => "WEB",
                                3 => "CODE",
                                _ => "MISC",
                            };
                            let marker = if workspace == self.active_workspace {
                                "▶"
                            } else {
                                " "
                            };
                            ui.label(
                                RichText::new(format!("{marker}  {workspace:02}  {name}"))
                                    .monospace()
                                    .color(if workspace == self.active_workspace {
                                        TEXT
                                    } else {
                                        MUTED
                                    }),
                            );
                        }
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new("CTRL+ALT+← / →")
                                .monospace()
                                .size(10.0)
                                .color(MUTED),
                        );
                        ui.label(
                            RichText::new("switch workspace")
                                .monospace()
                                .size(10.0)
                                .color(MUTED),
                        );
                    });
            }

            if self.dashboard.windows {
                egui::Frame::new()
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.0, BORDER))
                    .inner_margin(egui::Margin::same(12))
                     .show(
                        &mut columns[visible_widgets
                            .iter()
                            .position(|widget| *widget == DashboardWidget::Windows)
                            .unwrap_or(0)],
                        |ui| {
                        ui.label(
                            RichText::new("┌─ WINDOWS")
                                .monospace()
                                .strong()
                                .color(ACCENT),
                        );
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(format!("INTERNAL  {:02}", local_windows))
                                .monospace()
                                .color(TEXT),
                        );
                        ui.label(
                            RichText::new(format!("COMPOSITOR {:02}", compositor_windows.len()))
                                .monospace()
                                .color(TEXT),
                        );
                        ui.add_space(8.0);
                        for window in compositor_windows.iter().take(3) {
                            let title = if window.title.is_empty() {
                                &window.app_id
                            } else {
                                &window.title
                            };
                            ui.label(
                                RichText::new(format!("· {}", title))
                                    .monospace()
                                    .size(10.0)
                                    .color(MUTED),
                            );
                        }
                        if compositor_windows.is_empty() && local_windows == 0 {
                            ui.label(
                                RichText::new("No application windows")
                                    .monospace()
                                    .size(10.0)
                                    .color(MUTED),
                            );
                        }
                    });
            }

            if self.dashboard.system {
                egui::Frame::new()
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.0, BORDER))
                    .inner_margin(egui::Margin::same(12))
                     .show(
                        &mut columns[visible_widgets
                            .iter()
                            .position(|widget| *widget == DashboardWidget::System)
                            .unwrap_or(0)],
                        |ui| {
                        ui.label(
                            RichText::new("┌─ SYSTEM")
                                .monospace()
                                .strong()
                                .color(ACCENT),
                        );
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("COMPOSITOR")
                                    .monospace()
                                    .size(10.0)
                                    .color(MUTED),
                            );
                            ui.label(
                                RichText::new(compositor_status)
                                    .monospace()
                                    .size(10.0)
                                    .color(if self.window_backend.available() {
                                        GREEN
                                    } else {
                                        MUTED
                                    }),
                            );
                        });
                        ui.label(
                            RichText::new(format!("APPLICATIONS  {:03}", installed_apps))
                                .monospace()
                                .color(TEXT),
                        );
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new("CTRL+SPACE  launch")
                                .monospace()
                                .size(10.0)
                                .color(MUTED),
                        );
                        ui.label(
                            RichText::new("ESC          dismiss")
                                .monospace()
                                .size(10.0)
                                .color(MUTED),
                        );
                    });
            }
        });
    }

    fn windows(&mut self, ctx: &egui::Context) {
        let mut closed = Vec::new();
        let mut minimized = Vec::new();
        let mut focused = Vec::new();
        let active_window = self.window_manager.active_window();
        let launcher_open = self.launcher_open;
        let terminal_sessions = &mut self.terminal_sessions;
        let terminal_errors = &self.terminal_errors;

        for window in self.window_manager.windows_mut() {
            if window.minimized || window.workspace != self.active_workspace {
                continue;
            }
            let mut open = window.open;
            let response = egui::Window::new(window.app.title())
                .id(Id::new(("terminal-desktop-window", window.id)))
                .open(&mut open)
                .default_size(Vec2::new(520.0, 330.0))
                .min_size(Vec2::new(320.0, 220.0))
                .resizable(true)
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(window.app.icon()).size(20.0).color(ACCENT));
                        ui.label(RichText::new(window.app.title()).strong().color(TEXT));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("Minimize").clicked() {
                                window.minimized = true;
                            }
                        });
                    });
                    ui.separator();
                    match window.app {
                        DesktopApp::Terminal | DesktopApp::Files => {
                            if let Some(pane) = terminal_sessions.get_mut(&window.id) {
                                pane.ui(ui, active_window == Some(window.id) && !launcher_open);
                            } else if let Some(error) = terminal_errors.get(&window.id) {
                                let command = if window.app == DesktopApp::Files { "yazi" } else { "oursh" };
                                ui.colored_label(
                                    Color32::LIGHT_RED,
                                    format!("Could not start {}: {error}", window.app.title()),
                                );
                                ui.label(
                                    RichText::new(format!("Make sure `{command}` is installed and available on PATH."))
                                        .size(11.0)
                                        .color(MUTED),
                                );
                            } else {
                                ui.label(RichText::new("Starting terminal session…").color(MUTED));
                            }
                        }
                        DesktopApp::Steam => {
                            ui.label(RichText::new("Steam is launched as an external graphical application.").color(MUTED));
                            ui.label(RichText::new("Its window is managed by the temporary host window adapter until Terminal Desktop has its own lightweight window manager.").size(12.0).color(MUTED));
                        }
                    }
                });
            window.open = open;
            if !open {
                closed.push(window.id);
            }
            if window.minimized {
                minimized.push(window.id);
            }
            if response
                .as_ref()
                .is_some_and(|response| response.response.clicked())
            {
                focused.push(window.id);
            }
        }

        for id in focused {
            self.window_manager.focus(id);
        }
        for id in minimized {
            self.window_manager.minimize(id);
        }
        for id in closed {
            self.window_manager.close(id);
            self.terminal_sessions.remove(&id);
            self.terminal_errors.remove(&id);
            self.terminal_app_windows
                .retain(|_, window_id| *window_id != id);
        }
    }

    fn launcher(&mut self, ctx: &egui::Context) {
        if !self.launcher_open {
            return;
        }

        let query = self.launcher_query.to_lowercase();
        let mut entries = [DesktopApp::Terminal, DesktopApp::Files, DesktopApp::Steam]
            .into_iter()
            .filter(|app| app.title().to_lowercase().contains(&query))
            .map(|app| {
                (
                    format!("builtin:{}", app.title().to_lowercase()),
                    format!("{}  {}", app.icon(), app.title()),
                    true,
                )
            })
            .collect::<Vec<_>>();

        let mut installed = self
            .app_registry
            .apps()
            .iter()
            .filter(|app| app.matches(&query))
            .cloned()
            .collect::<Vec<_>>();
        installed.sort_by_key(|app| !self.app_registry.is_favorite(&app.id));
        entries.extend(installed.into_iter().map(|app| {
            (
                app.id,
                format!("{}  {}", app.icon.as_deref().unwrap_or("◇"), app.name),
                false,
            )
        }));

        if entries.is_empty() {
            self.launcher_selection = 0;
        } else {
            self.launcher_selection = self.launcher_selection.min(entries.len() - 1);
        }

        let (up, down, enter) = ctx.input(|input| {
            (
                input.key_pressed(egui::Key::ArrowUp),
                input.key_pressed(egui::Key::ArrowDown),
                input.key_pressed(egui::Key::Enter),
            )
        });
        if up && !entries.is_empty() {
            self.launcher_selection = self.launcher_selection.saturating_sub(1);
        }
        if down && !entries.is_empty() {
            self.launcher_selection =
                (self.launcher_selection + 1).min(entries.len().saturating_sub(1));
        }
        if enter {
            if let Some((id, _, builtin)) = entries.get(self.launcher_selection).cloned() {
                if builtin {
                    let app = match id.as_str() {
                        "builtin:terminal" => Some(DesktopApp::Terminal),
                        "builtin:files" => Some(DesktopApp::Files),
                        "builtin:steam" => Some(DesktopApp::Steam),
                        _ => None,
                    };
                    if let Some(app) = app {
                        self.open_app(app);
                    }
                } else {
                    self.launch_discovered_app(&id);
                }
            }
            return;
        }

        egui::Area::new(Id::new("terminal-desktop-launcher"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.0, ACCENT))
                    .corner_radius(egui::CornerRadius::same(0))
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_min_width(430.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("┌─ APPLICATIONS")
                                    .monospace()
                                    .strong()
                                    .color(ACCENT),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("✕").clicked() {
                                    self.launcher_open = false;
                                }
                                if ui
                                    .small_button("↻")
                                    .on_hover_text("Rescan installed applications")
                                    .clicked()
                                {
                                    self.refresh_applications();
                                }
                            });
                        });
                        ui.add_space(10.0);
                        let query_changed = ui
                            .add(
                                egui::TextEdit::singleline(&mut self.launcher_query)
                                    .hint_text("Search installed applications…")
                                    .desired_width(f32::INFINITY),
                            )
                            .changed();
                        if query_changed {
                            self.launcher_selection = 0;
                        }
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new("↑ / ↓ select     ENTER launch     ESC close")
                                .monospace()
                                .size(10.0)
                                .color(MUTED),
                        );
                        ui.add_space(8.0);
                        for (index, (id, label, builtin)) in entries.iter().enumerate() {
                            let selected = index == self.launcher_selection;
                            let row =
                                ui.add(
                                    egui::Button::new(
                                        RichText::new(format!(
                                            "{} {}",
                                            if selected { "▶" } else { " " },
                                            label
                                        ))
                                        .monospace()
                                        .color(if selected { ACCENT } else { TEXT }),
                                    )
                                    .fill(if selected { RAISED } else { BG })
                                    .min_size(Vec2::new(390.0, 32.0)),
                                );
                            if row.clicked() {
                                self.launcher_selection = index;
                                if *builtin {
                                    let app = match id.as_str() {
                                        "builtin:terminal" => Some(DesktopApp::Terminal),
                                        "builtin:files" => Some(DesktopApp::Files),
                                        "builtin:steam" => Some(DesktopApp::Steam),
                                        _ => None,
                                    };
                                    if let Some(app) = app {
                                        self.open_app(app);
                                    }
                                } else {
                                    self.launch_discovered_app(id);
                                }
                            }
                        }
                        if entries.is_empty() {
                            ui.label(
                                RichText::new("No matching applications found.")
                                    .monospace()
                                    .color(MUTED),
                            );
                        }
                    });
            });
    }
}

impl eframe::App for TerminalDesktop {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let (previous_workspace, next_workspace) = ctx.input(|input| {
            (
                input.key_pressed(egui::Key::ArrowLeft)
                    && input.modifiers.ctrl
                    && input.modifiers.alt,
                input.key_pressed(egui::Key::ArrowRight)
                    && input.modifiers.ctrl
                    && input.modifiers.alt,
            )
        });
        if previous_workspace {
            self.active_workspace = if self.active_workspace == 1 {
                self.workspace_count
            } else {
                self.active_workspace - 1
            };
        } else if next_workspace {
            self.active_workspace = self.active_workspace % self.workspace_count + 1;
        }
        if previous_workspace || next_workspace {
            self.save_settings();
        }
        if (previous_workspace || next_workspace) && self.window_backend.available() {
            if let Err(error) = self.window_backend.set_workspace(self.active_workspace) {
                self.discovery_errors.push(error);
            }
            self.window_backend.refresh_now();
        }
        let open_launcher =
            ctx.input(|input| input.key_pressed(egui::Key::Space) && input.modifiers.ctrl);
        let close_launcher = ctx.input(|input| input.key_pressed(egui::Key::Escape));
        if open_launcher {
            self.show_launcher();
        }
        if close_launcher {
            self.launcher_open = false;
        }

        ui.vertical(|ui| {
            self.topbar(ui);
            ui.add_space(6.0);
            // Keep the upper canvas open for application surfaces. The dashboard
            // widgets are part of the desktop background and are always rendered
            // underneath native application windows by the compositor.
            ui.add_space((ui.available_height() - 300.0).max(24.0));
            self.dashboard_widgets(ui);
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!("┌{}", "─".repeat(110)))
                    .monospace()
                    .color(BORDER),
            );
            ui.horizontal(|ui| {
                ui.label(RichText::new("│").monospace().color(BORDER));
                ui.label(RichText::new("Ctrl+Space").monospace().color(ACCENT));
                ui.label(
                    RichText::new(" open apps  ·  Ctrl+Alt+←/→ switch workspace")
                        .monospace()
                        .size(11.0)
                        .color(MUTED),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} windows",
                            self.window_manager
                                .windows()
                                .iter()
                                .filter(|window| window.workspace == self.active_workspace
                                    && !window.minimized)
                                .count()
                        ))
                        .monospace()
                        .size(11.0)
                        .color(MUTED),
                    );
                    ui.label(RichText::new("│").monospace().color(BORDER));
                });
            });
            ui.label(
                RichText::new(format!("└{}", "─".repeat(110)))
                    .monospace()
                    .color(BORDER),
            );
        });
        self.app_registry.poll_processes();
        self.window_backend.refresh_if_due();
        self.windows(&ctx);
        self.launcher(&ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_settings_round_trip_and_clamp_workspace_values() {
        let path = std::env::temp_dir().join(format!(
            "terminal-desktop-settings-{}.conf",
            std::process::id()
        ));
        let settings = DesktopSettings {
            workspace_count: 6,
            active_workspace: 5,
            dashboard: DashboardPreferences {
                workspace: false,
                windows: true,
                system: false,
                order: [
                    DashboardWidget::System,
                    DashboardWidget::Workspace,
                    DashboardWidget::Windows,
                ],
            },
        };

        settings.save(&path).expect("settings should save");
        let loaded = DesktopSettings::load(&path);
        let _ = std::fs::remove_file(&path);

        assert_eq!(loaded.workspace_count, 6);
        assert_eq!(loaded.active_workspace, 5);
        assert!(!loaded.dashboard.workspace);
        assert!(loaded.dashboard.windows);
        assert!(!loaded.dashboard.system);
        assert_eq!(
            loaded.dashboard.order,
            [
                DashboardWidget::System,
                DashboardWidget::Workspace,
                DashboardWidget::Windows,
            ]
        );
    }

    #[test]
    fn desktop_settings_clamp_invalid_workspace_values() {
        let path = std::env::temp_dir().join(format!(
            "terminal-desktop-settings-invalid-{}.conf",
            std::process::id()
        ));
        std::fs::write(&path, "workspace_count=99\nactive_workspace=42\n")
            .expect("settings fixture should be written");

        let loaded = DesktopSettings::load(&path);
        let _ = std::fs::remove_file(&path);

        assert_eq!(loaded.workspace_count, 8);
        assert_eq!(loaded.active_workspace, 8);
    }

    #[test]
    fn internal_window_manager_tracks_window_lifecycle() {
        let mut manager = WindowManager::default();
        let terminal = manager.open(DesktopApp::Terminal);
        let files = manager.open(DesktopApp::Files);
        assert_ne!(terminal, files);
        assert_eq!(manager.active_window(), Some(files));

        manager.minimize(files);
        assert!(manager.windows()[1].minimized);
        assert_eq!(manager.active_window(), Some(terminal));

        manager.restore(files);
        assert!(!manager.windows()[1].minimized);
        assert_eq!(manager.active_window(), Some(files));

        manager.focus(terminal);
        assert_eq!(manager.active_window(), Some(terminal));

        manager.move_to_workspace(files, 2);
        assert_eq!(manager.windows()[1].workspace, 2);

        manager.close(terminal);
        assert_eq!(manager.windows().len(), 1);
        assert_eq!(manager.active_window(), Some(files));
    }
}
