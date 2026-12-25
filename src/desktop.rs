use eframe::egui::{self, Align, Align2, Color32, Id, Layout, RichText, Vec2};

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
    Browser,
    Settings,
}

impl DesktopApp {
    pub fn title(self) -> &'static str {
        match self {
            Self::Terminal => "Terminal",
            Self::Files => "Files",
            Self::Browser => "Browser",
            Self::Settings => "Settings",
        }
    }
    fn icon(self) -> &'static str {
        match self {
            Self::Terminal => ">_",
            Self::Files => "▤",
            Self::Browser => "◎",
            Self::Settings => "⚙",
        }
    }
    fn description(self) -> &'static str {
        match self {
            Self::Terminal => "A home for oursh and terminal sessions.",
            Self::Files => "Files, folders, and mounted volumes.",
            Self::Browser => "A space for embedded web applications.",
            Self::Settings => "Customize the desktop and its behavior.",
        }
    }
}

#[derive(Clone, Debug)]
pub struct DesktopWindow {
    pub id: u64,
    pub app: DesktopApp,
    pub open: bool,
    pub minimized: bool,
}

#[derive(Default, Debug)]
pub struct WindowManager {
    windows: Vec<DesktopWindow>,
    next_id: u64,
    active_window: Option<u64>,
}

impl WindowManager {
    pub fn open(&mut self, app: DesktopApp) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.windows.push(DesktopWindow {
            id,
            app,
            open: true,
            minimized: false,
        });
        self.active_window = Some(id);
        id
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
    active_workspace: usize,
    workspace_count: usize,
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
        Self {
            page: Page::Home,
            window_manager: WindowManager::default(),
            launcher_open: false,
            launcher_query: String::new(),
            active_workspace: 1,
            workspace_count: 3,
        }
    }

    fn open_app(&mut self, app: DesktopApp) {
        self.window_manager.open(app);
        self.launcher_open = false;
    }

    fn topbar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("desktop-topbar")
            .exact_height(58.0)
            .frame(
                egui::Frame::new()
                    .fill(SIDEBAR)
                    .stroke(egui::Stroke::new(1.0, BORDER))
                    .inner_margin(egui::Margin::same(12)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new("◈  TERMINAL DESKTOP")
                            .strong()
                            .size(14.0)
                            .color(TEXT),
                    );
                    ui.add_space(18.0);
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("⌕  Search apps and files").color(MUTED),
                            )
                            .fill(SURFACE)
                            .min_size(Vec2::new(230.0, 32.0)),
                        )
                        .clicked()
                    {
                        self.launcher_open = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new("●  NIRI SESSION  ·  PREVIEW")
                                .size(11.0)
                                .color(GREEN),
                        );
                        ui.add_space(14.0);
                        if ui.small_button("›").clicked() {
                            self.active_workspace =
                                (self.active_workspace % self.workspace_count) + 1;
                        }
                        if ui.small_button("‹").clicked() {
                            self.active_workspace = if self.active_workspace == 1 {
                                self.workspace_count
                            } else {
                                self.active_workspace - 1
                            };
                        }
                        ui.label(
                            RichText::new(format!("WORKSPACE {}", self.active_workspace))
                                .size(11.0)
                                .color(MUTED),
                        );
                    });
                });
            });
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("desktop-sidebar")
            .exact_width(76.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(SIDEBAR)
                    .stroke(egui::Stroke::new(1.0, BORDER))
                    .inner_margin(egui::Margin::same(10)),
            )
            .show(ctx, |ui| {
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
                                .min_size(Vec2::new(48.0, 48.0));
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
                                    .min_size(Vec2::new(48.0, 48.0)),
                            )
                            .on_hover_text("Open application launcher")
                            .clicked()
                        {
                            self.launcher_open = true;
                        }
                    });
                });
            });
    }

    fn dock(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("desktop-dock")
            .exact_height(82.0)
            .frame(
                egui::Frame::new()
                    .fill(BG)
                    .inner_margin(egui::Margin::same(12)),
            )
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.horizontal(|ui| {
                        ui.add_space((ui.available_width() * 0.5 - 150.0).max(0.0));
                        for app in [
                            DesktopApp::Terminal,
                            DesktopApp::Files,
                            DesktopApp::Browser,
                            DesktopApp::Settings,
                        ] {
                            let button =
                                egui::Button::new(RichText::new(app.icon()).size(22.0).color(TEXT))
                                    .fill(SURFACE)
                                    .min_size(Vec2::new(54.0, 48.0));
                            if ui.add(button).on_hover_text(app.title()).clicked() {
                                self.open_app(app);
                            }
                            ui.add_space(8.0);
                        }
                    });
                    ui.label(RichText::new("TERMINAL DESKTOP").size(9.0).color(MUTED));
                });
            });
    }

    fn workspace(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BG)
                    .inner_margin(egui::Margin::same(28)),
            )
            .show(ctx, |ui| {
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
                                    RichText::new(
                                        "One shell, one visual environment, and room to grow.",
                                    )
                                    .size(14.0)
                                    .color(MUTED),
                                );
                                ui.add_space(18.0);
                                if ui.button("＋  Open app launcher").clicked() {
                                    self.launcher_open = true;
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
                    for app in [
                        DesktopApp::Terminal,
                        DesktopApp::Files,
                        DesktopApp::Browser,
                        DesktopApp::Settings,
                    ] {
                        egui::Frame::new()
                            .fill(SURFACE)
                            .stroke(egui::Stroke::new(1.0, BORDER))
                            .corner_radius(egui::CornerRadius::same(14))
                            .inner_margin(egui::Margin::same(14))
                            .show(ui, |ui| {
                                ui.set_min_width(205.0);
                                ui.set_min_height(102.0);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(app.icon()).size(25.0).color(ACCENT));
                                    ui.vertical(|ui| {
                                        ui.label(RichText::new(app.title()).strong().color(TEXT));
                                        ui.label(
                                            RichText::new(app.description())
                                                .size(11.0)
                                                .color(MUTED),
                                        );
                                    });
                                });
                                ui.add_space(8.0);
                                if ui.button("Open window  ↗").clicked() {
                                    self.open_app(app);
                                }
                            });
                    }
                });
                ui.add_space(22.0);
                ui.label(
                    RichText::new("WINDOW MANAGER")
                        .size(11.0)
                        .strong()
                        .color(MUTED),
                );
                ui.add_space(8.0);
                let open_count = self.window_manager.windows().len();
                let minimized_count = self
                    .window_manager
                    .windows()
                    .iter()
                    .filter(|w| w.minimized)
                    .count();
                egui::Frame::new()
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.0, BORDER))
                    .corner_radius(egui::CornerRadius::same(12))
                    .inner_margin(egui::Margin::same(14))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("{open_count} open windows")).color(TEXT),
                            );
                            ui.label(
                                RichText::new(format!("· {minimized_count} minimized"))
                                    .color(MUTED),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("＋  New terminal window").clicked() {
                                    self.open_app(DesktopApp::Terminal);
                                }
                            });
                        });
                        if minimized_count > 0 {
                            let items = self
                                .window_manager
                                .windows()
                                .iter()
                                .filter(|w| w.minimized)
                                .map(|w| (w.id, w.app.title()))
                                .collect::<Vec<_>>();
                            ui.horizontal_wrapped(|ui| {
                                for (id, title) in items {
                                    if ui.small_button(format!("Restore {title}")).clicked() {
                                        self.window_manager.restore(id);
                                    }
                                }
                            });
                        }
                    });
            });
    }

    fn windows(&mut self, ctx: &egui::Context) {
        let mut closed = Vec::new();
        let mut minimized = Vec::new();
        for window in self.window_manager.windows_mut() {
            if window.minimized {
                continue;
            }
            let mut open = window.open;
            egui::Window::new(window.app.title())
                .id(Id::new(("terminal-desktop-window", window.id)))
                .open(&mut open).default_size(Vec2::new(520.0, 330.0))
                .min_size(Vec2::new(320.0, 220.0)).resizable(true).collapsible(false)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(window.app.icon()).size(20.0).color(ACCENT));
                        ui.label(RichText::new(window.app.title()).strong().color(TEXT));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("Minimize").clicked() { window.minimized = true; }
                        });
                    });
                    ui.separator();
                    match window.app {
                        DesktopApp::Terminal => {
                            ui.label(RichText::new("Terminal engine integration").strong().color(TEXT));
                            egui::Frame::new().fill(Color32::from_rgb(10, 13, 19))
                                .corner_radius(egui::CornerRadius::same(10)).inner_margin(egui::Margin::same(16))
                                .show(ui, |ui| {
                                    ui.label(RichText::new("carlos@cachyos  ~/Projects/terminal").color(ACCENT).monospace());
                                    ui.add_space(8.0);
                                    ui.label(RichText::new("❯  _").color(GREEN).monospace());
                                    ui.label(RichText::new("The real terminal view will be mounted here.").size(12.0).color(MUTED).monospace());
                                });
                            ui.label(RichText::new("Window-manager placeholder only — no live PTY yet.").size(11.0).color(MUTED));
                        }
                        DesktopApp::Files => {
                            ui.label(RichText::new("File manager integration is a later milestone.").color(TEXT));
                            ui.label(RichText::new("This window is managed inside the desktop surface.").size(12.0).color(MUTED));
                        }
                        DesktopApp::Browser => {
                            ui.label(RichText::new("Embedded application rendering is a later milestone.").color(TEXT));
                            ui.label(RichText::new("The first real app must render and receive input without a separate OS window.").size(12.0).color(MUTED));
                        }
                        DesktopApp::Settings => {
                            ui.label(RichText::new("Desktop settings").strong().color(TEXT));
                            ui.label(RichText::new("Appearance, shortcuts, panels, and workspaces will live here.").color(MUTED));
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
        }
        for id in minimized {
            self.window_manager.minimize(id);
        }
        for id in closed {
            self.window_manager.close(id);
        }
    }

    fn launcher(&mut self, ctx: &egui::Context) {
        if !self.launcher_open {
            return;
        }
        egui::Area::new(Id::new("terminal-desktop-launcher"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.0, BORDER))
                    .corner_radius(egui::CornerRadius::same(18))
                    .inner_margin(egui::Margin::same(20))
                    .show(ui, |ui| {
                        ui.set_min_width(390.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("App launcher")
                                    .size(19.0)
                                    .strong()
                                    .color(TEXT),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("✕").clicked() {
                                    self.launcher_open = false;
                                }
                            });
                        });
                        ui.add_space(10.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.launcher_query)
                                .hint_text("Search applications…")
                                .desired_width(f32::INFINITY),
                        );
                        ui.add_space(12.0);
                        for app in [
                            DesktopApp::Terminal,
                            DesktopApp::Files,
                            DesktopApp::Browser,
                            DesktopApp::Settings,
                        ] {
                            if !app
                                .title()
                                .to_lowercase()
                                .contains(&self.launcher_query.to_lowercase())
                            {
                                continue;
                            }
                            let clicked = ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(format!(
                                            "{}     {}     ↗",
                                            app.icon(),
                                            app.title()
                                        ))
                                        .color(TEXT),
                                    )
                                    .fill(RAISED)
                                    .min_size(Vec2::new(350.0, 42.0)),
                                )
                                .clicked();
                            if clicked {
                                self.open_app(app);
                            }
                        }
                    });
            });
    }
}

impl eframe::App for TerminalDesktop {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.topbar(&ctx);
        self.sidebar(&ctx);
        self.dock(&ctx);
        self.workspace(&ctx);
        self.windows(&ctx);
        self.launcher(&ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn internal_window_manager_tracks_window_lifecycle() {
        let mut manager = WindowManager::default();
        let terminal = manager.open(DesktopApp::Terminal);
        let files = manager.open(DesktopApp::Files);
        assert_ne!(terminal, files);
        assert_eq!(manager.active_window(), Some(files));
        manager.minimize(files);
        assert!(manager.windows()[1].minimized);
        manager.restore(files);
        assert!(!manager.windows()[1].minimized);
        assert_eq!(manager.active_window(), Some(files));
        manager.close(files);
        assert_eq!(manager.windows().len(), 1);
        assert_eq!(manager.active_window(), Some(terminal));
    }
}
