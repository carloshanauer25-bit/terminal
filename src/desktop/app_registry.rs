//! Application metadata, XDG discovery, favorites, and process lifecycle.

use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AppCategory {
    Development,
    Game,
    Graphics,
    Network,
    Office,
    AudioVideo,
    Education,
    System,
    Utility,
    #[default]
    Other,
}

impl AppCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::Development => "Development",
            Self::Game => "Games",
            Self::Graphics => "Graphics",
            Self::Network => "Internet",
            Self::Office => "Office",
            Self::AudioVideo => "Audio & Video",
            Self::Education => "Education",
            Self::System => "System",
            Self::Utility => "Utilities",
            Self::Other => "Other",
        }
    }

    fn from_desktop_categories(raw: &str) -> Self {
        let categories = raw.split(';').collect::<HashSet<_>>();
        for (names, category) in [
            (&["Development", "IDE"][..], Self::Development),
            (&["Game"][..], Self::Game),
            (
                &["Graphics", "Photography", "2DGraphics", "3DGraphics"][..],
                Self::Graphics,
            ),
            (
                &["Network", "WebBrowser", "Email", "Chat"][..],
                Self::Network,
            ),
            (
                &["Office", "WordProcessor", "Spreadsheet"][..],
                Self::Office,
            ),
            (
                &["AudioVideo", "Audio", "Video", "Player"][..],
                Self::AudioVideo,
            ),
            (&["Education"][..], Self::Education),
            (&["System", "Settings", "Monitor"][..], Self::System),
            (
                &["Utility", "TextEditor", "FileManager", "TerminalEmulator"][..],
                Self::Utility,
            ),
        ] {
            if names.iter().any(|name| categories.contains(*name)) {
                return category;
            }
        }
        Self::Other
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredApp {
    pub id: String,
    pub name: String,
    pub comment: String,
    pub icon: Option<String>,
    pub executable: String,
    pub args: Vec<String>,
    pub source: PathBuf,
    pub category: AppCategory,
    pub keywords: Vec<String>,
    pub startup_wm_class: Option<String>,
    pub dbus_activatable: bool,
    pub terminal: bool,
}

impl DiscoveredApp {
    pub fn matches(&self, query: &str) -> bool {
        let query = query.to_lowercase();
        query.is_empty()
            || self.name.to_lowercase().contains(&query)
            || self.id.to_lowercase().contains(&query)
            || self.comment.to_lowercase().contains(&query)
            || self
                .keywords
                .iter()
                .any(|word| word.to_lowercase().contains(&query))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppStatus {
    Ready,
    Running,
    Exited { code: Option<i32> },
    Launched,
    InTerminal,
    Failed(String),
}

impl AppStatus {
    pub fn label(&self) -> String {
        match self {
            Self::Ready => "READY".into(),
            Self::Running => "RUNNING".into(),
            Self::Exited { code: Some(0) } => "CLOSED".into(),
            Self::Exited { code: Some(code) } => format!("EXITED ({code})"),
            Self::Exited { code: None } => "EXITED".into(),
            Self::Launched => "LAUNCHED".into(),
            Self::InTerminal => "OPEN IN TERMINAL".into(),
            Self::Failed(message) => format!("FAILED: {message}"),
        }
    }
}

/// A launched GUI application and its process group.
struct ManagedProcess {
    app_id: String,
    child: Option<Child>,
    #[cfg(unix)]
    process_group: Option<i32>,
    exit_code: Option<Option<i32>>,
    failure: Option<String>,
}

#[derive(Default)]
pub struct AppRegistry {
    apps: Vec<DiscoveredApp>,
    favorites: HashSet<String>,
    statuses: HashMap<String, AppStatus>,
    processes: Vec<ManagedProcess>,
    favorites_path: Option<PathBuf>,
}

impl AppRegistry {
    pub fn new() -> Self {
        let mut registry = Self {
            favorites_path: config_directory().map(|path| path.join("favorites.txt")),
            ..Self::default()
        };
        registry.load_favorites();
        registry.refresh();
        registry
    }

    pub fn apps(&self) -> &[DiscoveredApp] {
        &self.apps
    }

    pub fn favorites(&self) -> impl Iterator<Item = &DiscoveredApp> {
        self.apps
            .iter()
            .filter(|app| self.favorites.contains(&app.id))
    }

    pub fn is_favorite(&self, id: &str) -> bool {
        self.favorites.contains(id)
    }

    pub fn set_favorite(&mut self, id: &str, favorite: bool) -> std::io::Result<()> {
        if favorite {
            self.favorites.insert(id.to_owned());
        } else {
            self.favorites.remove(id);
        }
        self.save_favorites()
    }

    pub fn status(&self, id: &str) -> AppStatus {
        if self.processes.iter().any(|process| process.app_id == id) {
            AppStatus::Running
        } else {
            self.statuses.get(id).cloned().unwrap_or(AppStatus::Ready)
        }
    }

    /// Resolve a native compositor window to an installed or launched app.
    /// Process-group identity is preferred; desktop-entry identity is the fallback.
    pub fn app_for_window(
        &self,
        process_group: Option<i32>,
        compositor_app_id: &str,
    ) -> Option<String> {
        #[cfg(unix)]
        if let Some(app_id) = process_group.and_then(|group| {
            self.processes
                .iter()
                .find(|process| process.process_group == Some(group))
                .map(|process| process.app_id.clone())
        }) {
            return Some(app_id);
        }

        let compositor_app_id = compositor_app_id.trim();
        if compositor_app_id.is_empty() {
            return None;
        }
        self.apps
            .iter()
            .find(|app| {
                app.startup_wm_class
                    .as_deref()
                    .is_some_and(|class| class.eq_ignore_ascii_case(compositor_app_id))
                    || app
                        .id
                        .strip_suffix(".desktop")
                        .unwrap_or(&app.id)
                        .eq_ignore_ascii_case(compositor_app_id)
                    || Path::new(&app.executable)
                        .file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.eq_ignore_ascii_case(compositor_app_id))
            })
            .map(|app| app.id.clone())
    }

    pub fn refresh(&mut self) {
        self.apps = discover();
        self.poll_processes();
    }

    pub fn launch(&mut self, id: &str) -> Result<(), String> {
        let Some(app) = self.apps.iter().find(|app| app.id == id) else {
            return Err(format!("Application '{id}' is no longer installed"));
        };
        if app.dbus_activatable {
            return self.launch_dbus(id);
        }
        let executable = app.executable.clone();
        let args = app.args.clone();
        self.launch_command(id, &executable, &args)
    }

    /// Activate an application using the freedesktop.org D-Bus desktop-entry
    /// contract. This intentionally does not pretend the short-lived gdbus
    /// client is the application's lifetime; until a window is observed, the
    /// status remains LAUNCHED rather than RUNNING.
    fn launch_dbus(&mut self, id: &str) -> Result<(), String> {
        let bus_name = id.strip_suffix(".desktop").unwrap_or(id);
        if !valid_dbus_name(bus_name) {
            return Err(format!("'{id}' is not a valid D-Bus application ID"));
        }
        let object_path = dbus_object_path(bus_name);
        let output = Command::new("gdbus")
            .args(["call", "--session", "--dest", bus_name, "--object-path"])
            .arg(&object_path)
            .args(["--method", "org.freedesktop.Application.Activate", "{}"])
            .output()
            .map_err(|error| format!("Could not run gdbus for '{id}': {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "D-Bus activation for '{id}' failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        self.statuses.insert(id.to_owned(), AppStatus::Launched);
        Ok(())
    }

    /// Launch a first-party or built-in external command through the same
    /// supervisor used for discovered desktop applications.
    pub fn launch_command(
        &mut self,
        id: &str,
        executable: &str,
        args: &[String],
    ) -> Result<(), String> {
        let mut command = Command::new(executable);
        command.args(args);
        // Give each GUI launch its own process group. Many Linux GUI launchers
        // spawn the real application process and then exit; tracking the group
        // avoids immediately reporting those applications as closed.
        #[cfg(unix)]
        command.process_group(0);

        match command.spawn() {
            Ok(child) => {
                #[cfg(unix)]
                let process_group = Some(child.id() as i32);
                self.processes.push(ManagedProcess {
                    app_id: id.to_owned(),
                    child: Some(child),
                    #[cfg(unix)]
                    process_group,
                    exit_code: None,
                    failure: None,
                });
                self.statuses.insert(id.to_owned(), AppStatus::Running);
                Ok(())
            }
            Err(error) => {
                let message = error.to_string();
                self.statuses
                    .insert(id.to_owned(), AppStatus::Failed(message.clone()));
                Err(message)
            }
        }
    }

    pub fn poll_processes(&mut self) {
        let mut finished: Vec<(usize, String, ExitCode)> = Vec::new();
        for (index, process) in self.processes.iter_mut().enumerate() {
            if let Some(child) = process.child.as_mut() {
                match child.try_wait() {
                    Ok(Some(status)) => {
                        process.exit_code = Some(status.code());
                        process.child = None;
                    }
                    Ok(None) => {}
                    Err(error) => {
                        process.failure = Some(error.to_string());
                        process.child = None;
                    }
                }
            }

            #[cfg(unix)]
            let still_running = process.process_group.is_some_and(process_group_exists);
            #[cfg(not(unix))]
            let still_running = process.child.is_some();

            if !still_running {
                let result = if let Some(message) = process.failure.take() {
                    ExitCode::Error(message)
                } else {
                    ExitCode::Exited(process.exit_code.flatten())
                };
                finished.push((index, process.app_id.clone(), result));
            }
        }

        for (index, app_id, code) in finished.into_iter().rev() {
            self.processes.remove(index);
            match code {
                ExitCode::Exited(code) => {
                    self.statuses.insert(app_id, AppStatus::Exited { code });
                }
                ExitCode::Error(message) => {
                    self.statuses.insert(app_id, AppStatus::Failed(message));
                }
            }
        }
    }

    fn load_favorites(&mut self) {
        let Some(path) = &self.favorites_path else {
            return;
        };
        if let Ok(contents) = fs::read_to_string(path) {
            self.favorites = contents
                .lines()
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
                .collect();
        }
    }

    fn save_favorites(&self) -> std::io::Result<()> {
        let Some(path) = &self.favorites_path else {
            return Ok(());
        };
        let Some(parent) = path.parent() else {
            return Ok(());
        };
        fs::create_dir_all(parent)?;
        let mut favorites = self.favorites.iter().collect::<Vec<_>>();
        favorites.sort();
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(path)?;
        for id in favorites {
            writeln!(file, "{id}")?;
        }
        Ok(())
    }
}

#[cfg(unix)]
fn process_group_exists(process_group: i32) -> bool {
    // A process group remains observable after its original launcher exits,
    // as long as a child GUI process is still alive.
    let result = unsafe { libc::kill(-process_group, 0) };
    result == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

enum ExitCode {
    Exited(Option<i32>),
    Error(String),
}

fn config_directory() -> Option<PathBuf> {
    if let Some(config) = std::env::var_os("XDG_CONFIG_HOME") {
        return Some(PathBuf::from(config).join("terminal-desktop"));
    }
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config/terminal-desktop"))
}

/// Discover visible XDG application entries. Earlier data directories win.
pub fn discover() -> Vec<DiscoveredApp> {
    let mut directories = data_directories()
        .into_iter()
        .map(|directory| directory.join("applications"))
        .collect::<Vec<_>>();
    if let Some(home) = std::env::var_os("HOME") {
        directories
            .push(PathBuf::from(home).join(".local/share/flatpak/exports/share/applications"));
    }
    directories.push(PathBuf::from("/var/lib/flatpak/exports/share/applications"));

    let desktops = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let desktops = desktops
        .split(':')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    let mut seen = HashSet::new();
    let mut apps = Vec::new();

    for directory in directories {
        let mut files = Vec::new();
        collect_desktop_files(&directory, &mut files);
        files.sort();
        for path in files {
            let relative = path.strip_prefix(&directory).unwrap_or(&path);
            let id = relative.to_string_lossy().replace('/', "-");
            if !seen.insert(id.clone()) {
                continue;
            }
            if let Some(app) = parse_entry(&path, id, &desktops) {
                apps.push(app);
            }
        }
    }
    let steam_games = discover_steam_games(&apps);
    apps.extend(steam_games);
    let appimages = discover_appimages(&apps);
    apps.extend(appimages);
    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    apps
}
fn discover_appimages(apps: &[DiscoveredApp]) -> Vec<DiscoveredApp> {
    let mut directories = vec![PathBuf::from("/opt")];
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        directories.extend([
            home.join("Applications"),
            home.join("Apps"),
            home.join(".local/bin"),
            home.join(".local/share/appimages"),
        ]);
    }

    let known_executables = apps
        .iter()
        .map(|app| {
            let path = PathBuf::from(&app.executable);
            path.canonicalize().unwrap_or(path)
        })
        .collect::<HashSet<_>>();
    let mut seen = HashSet::new();
    let mut discovered = Vec::new();
    for directory in directories {
        for path in collect_appimages(&directory, 2) {
            let canonical = path.canonicalize().unwrap_or(path.clone());
            if !seen.insert(canonical.clone())
                || known_executables.contains(&canonical)
                || !is_executable_file(&canonical)
            {
                continue;
            }
            let Some(name) = canonical.file_stem().and_then(|name| name.to_str()) else {
                continue;
            };
            let app = DiscoveredApp {
                id: format!("appimage:{}", canonical.display()),
                name: name.to_owned(),
                comment: "AppImage application".to_owned(),
                icon: None,
                executable: canonical.to_string_lossy().into_owned(),
                args: Vec::new(),
                source: canonical,
                category: AppCategory::Other,
                keywords: vec!["appimage".to_owned()],
                startup_wm_class: None,
                dbus_activatable: false,
                terminal: false,
            };
            // AppImage entries are direct executable launches, never shell commands.
            discovered.push(app);
        }
    }
    discovered
}

fn collect_appimages(directory: &Path, depth: usize) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) && depth > 0 {
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            paths.extend(collect_appimages(&path, depth - 1));
        } else if is_appimage_path(&path) {
            paths.push(path);
        }
    }
    paths
}

fn is_appimage_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("AppImage"))
}

#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    fs::metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}

fn discover_steam_games(apps: &[DiscoveredApp]) -> Vec<DiscoveredApp> {
    let steam_launcher = apps
        .iter()
        .find(|app| !app.dbus_activatable && app.name.eq_ignore_ascii_case("steam"))
        .or_else(|| {
            apps.iter().find(|app| {
                !app.dbus_activatable
                    && app
                        .id
                        .to_ascii_lowercase()
                        .contains("com.valvesoftware.steam")
            })
        })
        .map(|app| (app.executable.clone(), app.args.clone()))
        .or_else(|| program_exists("steam").then(|| ("steam".to_owned(), Vec::new())));
    let Some((executable, launcher_args)) = steam_launcher else {
        return Vec::new();
    };

    let mut roots = Vec::new();
    if let Some(root) = std::env::var_os("STEAM_DIR") {
        roots.push(PathBuf::from(root));
    }
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        roots.extend([
            home.join(".local/share/Steam"),
            home.join(".steam/steam"),
            home.join(".steam/root"),
            home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
        ]);
    }

    let initial_roots = roots.clone();
    for root in initial_roots {
        let library_file = root.join("steamapps/libraryfolders.vdf");
        if let Ok(contents) = fs::read_to_string(library_file) {
            for (key, value) in parse_key_values(&contents) {
                if key == "path" || key.parse::<usize>().is_ok() {
                    roots.push(PathBuf::from(value));
                }
            }
        }
    }

    let mut seen_roots = HashSet::new();
    let mut games = Vec::new();
    let mut seen_ids = HashSet::new();
    for root in roots {
        let canonical = root.canonicalize().unwrap_or(root.clone());
        if !seen_roots.insert(canonical.clone()) {
            continue;
        }
        let steamapps = canonical.join("steamapps");
        let Ok(entries) = fs::read_dir(&steamapps) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(filename) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if !filename.starts_with("appmanifest_") || !filename.ends_with(".acf") {
                continue;
            }
            let Ok(contents) = fs::read_to_string(&path) else {
                continue;
            };
            let values = parse_key_values(&contents);
            let Some(app_id) = values
                .iter()
                .find(|(key, _)| key == "appid")
                .map(|(_, value)| value.clone())
            else {
                continue;
            };
            let Some(name) = values
                .iter()
                .find(|(key, _)| key == "name")
                .map(|(_, value)| value.clone())
            else {
                continue;
            };
            if !seen_ids.insert(app_id.clone()) {
                continue;
            }

            let mut args = launcher_args.clone();
            args.extend(["-applaunch".to_owned(), app_id.clone()]);
            games.push(DiscoveredApp {
                id: format!("steam:{app_id}"),
                name,
                comment: "Installed Steam game".to_owned(),
                icon: None,
                executable: executable.clone(),
                args,
                source: path,
                category: AppCategory::Game,
                keywords: vec!["steam".to_owned(), "game".to_owned()],
                startup_wm_class: Some(format!("steam_app_{app_id}")),
                dbus_activatable: false,
                terminal: false,
            });
        }
    }
    games
}

/// Parse the quoted key/value pairs used by Steam's VDF/ACF files.
fn parse_key_values(contents: &str) -> Vec<(String, String)> {
    contents
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if !line.starts_with('"') {
                return None;
            }
            let mut fields = Vec::new();
            let mut chars = line.chars().peekable();
            while chars.peek().is_some() {
                while chars.peek().is_some_and(|ch| ch.is_whitespace()) {
                    chars.next();
                }
                if chars.next()? != '"' {
                    break;
                }
                let mut field = String::new();
                let mut escaped = false;
                for ch in chars.by_ref() {
                    if escaped {
                        field.push(ch);
                        escaped = false;
                    } else if ch == '\\' {
                        escaped = true;
                    } else if ch == '"' {
                        break;
                    } else {
                        field.push(ch);
                    }
                }
                fields.push(field);
            }
            (fields.len() >= 2).then(|| (fields[0].clone(), fields[1].clone()))
        })
        .collect()
}

fn data_directories() -> Vec<PathBuf> {
    let home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from(".local/share"));
    let system =
        std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    let mut result = vec![home];
    result.extend(std::env::split_paths(&system));
    result
}

fn collect_desktop_files(directory: &Path, output: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            collect_desktop_files(&path, output);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "desktop")
        {
            output.push(path);
        }
    }
}

fn parse_entry(path: &Path, id: String, desktops: &[&str]) -> Option<DiscoveredApp> {
    let content = fs::read_to_string(path).ok()?;
    let mut in_entry = false;
    let mut values = HashMap::new();
    for raw in content.lines() {
        let line = raw.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry || line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            values.insert(key.trim().to_owned(), value.trim().to_owned());
        }
    }

    if values
        .get("Type")
        .is_some_and(|value| value != "Application")
        || values.get("Hidden").is_some_and(|value| value == "true")
        || values.get("NoDisplay").is_some_and(|value| value == "true")
    {
        return None;
    }
    let only_show = values
        .get("OnlyShowIn")
        .map(|v| v.split(';').filter(|s| !s.is_empty()).collect::<Vec<_>>());
    if only_show.as_ref().is_some_and(|allowed| {
        !desktops.is_empty() && !desktops.iter().any(|d| allowed.contains(d))
    }) {
        return None;
    }
    if values.get("NotShowIn").is_some_and(|hidden| {
        desktops
            .iter()
            .any(|d| hidden.split(';').any(|item| item == *d))
    }) {
        return None;
    }

    let name = values.get("Name")?.clone();
    let terminal = values
        .get("Terminal")
        .is_some_and(|value| value.eq_ignore_ascii_case("true"));
    let dbus_activatable = !terminal
        && values
            .get("DBusActivatable")
            .is_some_and(|value| value.eq_ignore_ascii_case("true"))
        && valid_dbus_name(id.strip_suffix(".desktop").unwrap_or(&id));
    let (executable, argv) = if dbus_activatable {
        // Per the Desktop Entry Specification, Exec is ignored for
        // DBusActivatable applications and may be omitted entirely.
        (String::new(), Vec::new())
    } else {
        let mut argv = parse_exec(values.get("Exec")?, &name, path)?;
        if argv.is_empty() {
            return None;
        }
        let executable = argv.remove(0);
        if values
            .get("TryExec")
            .is_some_and(|try_exec| !program_exists(try_exec))
            || !program_exists(&executable)
        {
            return None;
        }
        (executable, argv)
    };

    let category = AppCategory::from_desktop_categories(
        values
            .get("Categories")
            .map(String::as_str)
            .unwrap_or_default(),
    );
    let keywords = values
        .get("Keywords")
        .map(|value| {
            value
                .split(';')
                .filter(|word| !word.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    Some(DiscoveredApp {
        id,
        name,
        comment: values.get("Comment").cloned().unwrap_or_default(),
        icon: values.get("Icon").cloned(),
        executable,
        args: argv,
        source: path.to_path_buf(),
        category,
        keywords,
        startup_wm_class: values.get("StartupWMClass").cloned(),
        dbus_activatable,
        terminal,
    })
}

fn valid_dbus_name(name: &str) -> bool {
    if !name.contains('.') || name.starts_with('.') || name.ends_with('.') {
        return false;
    }
    name.split('.').all(|element| {
        !element.is_empty()
            && !element.starts_with(|ch: char| ch.is_ascii_digit())
            && element
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
    })
}

fn dbus_object_path(bus_name: &str) -> String {
    format!("/{}", bus_name.replace('.', "/").replace('-', "_"))
}

fn program_exists(program: &str) -> bool {
    let path = Path::new(program);
    if path.components().count() > 1 {
        return path.is_file();
    }
    std::env::var_os("PATH").is_some_and(|paths| {
        std::env::split_paths(&paths).any(|directory| directory.join(program).is_file())
    })
}

fn parse_exec(raw: &str, name: &str, desktop_file: &Path) -> Option<Vec<String>> {
    let tokens = shell_words(raw)?;
    let mut result = Vec::new();
    for token in tokens {
        let mut expanded = String::new();
        let mut chars = token.chars();
        while let Some(ch) = chars.next() {
            if ch != '%' {
                expanded.push(ch);
                continue;
            }
            match chars.next()? {
                '%' => expanded.push('%'),
                'c' => expanded.push_str(name),
                'k' => expanded.push_str(&desktop_file.to_string_lossy()),
                'f' | 'F' | 'u' | 'U' | 'i' | 'd' | 'D' | 'n' | 'N' | 'v' | 'm' => {}
                _ => return None,
            }
        }
        if !expanded.is_empty() {
            result.push(expanded);
        }
    }
    Some(result)
}

fn shell_words(input: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    let mut escaped = false;
    let mut started = false;
    for ch in input.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            started = true;
            continue;
        }
        match (quote, ch) {
            (Some('"'), '\\') => escaped = true,
            (Some(q), c) if c == q => quote = None,
            (None, '"' | '\'') => {
                quote = Some(ch);
                started = true;
            }
            (None, '\\') => escaped = true,
            (None, c) if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            (_, c) => {
                current.push(c);
                started = true;
            }
        }
    }
    if escaped || quote.is_some() {
        return None;
    }
    if started {
        words.push(current);
    }
    Some(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_window_can_match_desktop_entry_startup_class() {
        let app = DiscoveredApp {
            id: "org.mozilla.firefox.desktop".into(),
            name: "Firefox".into(),
            comment: String::new(),
            icon: None,
            executable: "/usr/bin/firefox".into(),
            args: Vec::new(),
            source: PathBuf::from("/usr/share/applications/org.mozilla.firefox.desktop"),
            category: AppCategory::Network,
            keywords: Vec::new(),
            startup_wm_class: Some("firefox".into()),
            dbus_activatable: false,
            terminal: false,
        };
        let registry = AppRegistry {
            apps: vec![app],
            ..AppRegistry::default()
        };

        assert_eq!(
            registry.app_for_window(None, "firefox"),
            Some("org.mozilla.firefox.desktop".into())
        );
    }

    #[test]
    fn dbus_activatable_entry_does_not_require_exec() {
        let path = std::env::temp_dir().join(format!(
            "terminal-desktop-dbus-{}-{}.desktop",
            std::process::id(),
            "fixture"
        ));
        fs::write(
            &path,
            "[Desktop Entry]\nType=Application\nName=DBus Fixture\nDBusActivatable=true\n",
        )
        .unwrap();

        let app = parse_entry(&path, "org.example.DBusFixture.desktop".into(), &[]).unwrap();
        let _ = fs::remove_file(&path);

        assert!(app.dbus_activatable);
        assert!(app.executable.is_empty());
        assert!(app.args.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn appimage_scanner_finds_executable_images() {
        let directory =
            std::env::temp_dir().join(format!("terminal-desktop-appimages-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let appimage = directory.join("Example.AppImage");
        fs::write(&appimage, b"fixture").unwrap();
        let mut permissions = fs::metadata(&appimage).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&appimage, permissions).unwrap();

        let found = collect_appimages(&directory, 2);
        assert_eq!(found, vec![appimage.clone()]);
        assert!(is_executable_file(&appimage));

        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn appimage_extension_is_detected_case_insensitively() {
        let path = Path::new("/home/user/Applications/Example.AppImage");
        assert!(is_appimage_path(path));
        assert!(is_appimage_path(Path::new("/tmp/Example.appimage")));
        assert_eq!(
            path.file_stem().and_then(|value| value.to_str()),
            Some("Example")
        );
    }

    #[test]
    fn steam_manifest_parser_reads_app_id_and_game_name() {
        let values = parse_key_values(
            "\"AppState\"\n{\n    \"appid\" \"440\"\n    \"name\" \"Team Fortress 2\"\n    \"StateFlags\" \"4\"\n}",
        );
        assert!(values.contains(&("appid".into(), "440".into())));
        assert!(values.contains(&("name".into(), "Team Fortress 2".into())));
    }

    #[test]
    fn steam_library_parser_reads_paths_from_old_and_new_formats() {
        let values = parse_key_values(
            "\"libraryfolders\"\n{\n    \"0\" \"/home/user/.local/share/Steam\"\n    \"1\"\n    {\n        \"path\" \"/mnt/games/SteamLibrary\"\n    }\n}",
        );
        assert!(values.contains(&("0".into(), "/home/user/.local/share/Steam".into())));
        assert!(values.contains(&("path".into(), "/mnt/games/SteamLibrary".into())));
    }

    #[test]
    fn terminal_desktop_entry_is_discovered_for_managed_pty_launch() {
        let path = std::env::temp_dir().join(format!(
            "terminal-desktop-tui-{}.desktop",
            std::process::id()
        ));
        fs::write(
            &path,
            "[Desktop Entry]\nType=Application\nName=TUI Fixture\nExec=/bin/true --flag\nTerminal=true\n",
        )
        .unwrap();

        let app = parse_entry(&path, "org.example.TuiFixture.desktop".into(), &[]).unwrap();
        let _ = fs::remove_file(&path);

        assert!(app.terminal);
        assert!(!app.dbus_activatable);
        assert_eq!(app.executable, "/bin/true");
        assert_eq!(app.args, ["--flag"]);
    }

    #[test]
    fn dbus_application_id_maps_to_spec_object_path() {
        assert!(valid_dbus_name("org.example.My-App"));
        assert_eq!(
            dbus_object_path("org.example.My-App"),
            "/org/example/My_App"
        );
        assert!(!valid_dbus_name("not-a-dbus-name"));
        assert!(!valid_dbus_name("org.7zip.Archiver"));
    }

    #[test]
    fn desktop_categories_map_to_useful_groups() {
        assert_eq!(
            AppCategory::from_desktop_categories("Game;"),
            AppCategory::Game
        );
        assert_eq!(
            AppCategory::from_desktop_categories("Network;WebBrowser;"),
            AppCategory::Network
        );
        assert_eq!(
            AppCategory::from_desktop_categories("Unknown;"),
            AppCategory::Other
        );
    }

    #[test]
    fn exec_parser_preserves_quoted_arguments_and_expands_name() {
        let args = parse_exec(
            "my-browser --profile \"Work Profile\" --name %c %%",
            "Browser",
            Path::new("/tmp/app.desktop"),
        )
        .unwrap();
        assert_eq!(
            args,
            [
                "my-browser",
                "--profile",
                "Work Profile",
                "--name",
                "Browser",
                "%"
            ]
        );
    }

    #[test]
    fn exec_parser_drops_file_placeholders_without_shelling_out() {
        let args = parse_exec(
            "viewer %f --title %c",
            "Image Viewer",
            Path::new("/tmp/viewer.desktop"),
        )
        .unwrap();
        assert_eq!(args, ["viewer", "--title", "Image Viewer"]);
    }

    #[test]
    fn malformed_quotes_are_rejected() {
        assert!(parse_exec("app \"unfinished", "App", Path::new("/tmp/app.desktop")).is_none());
    }
}
