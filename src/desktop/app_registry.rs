//! Linux XDG application discovery from installed .desktop launchers.
//! Launch commands are parsed into argv and executed directly; no shell is involved.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredApp {
    pub id: String,
    pub name: String,
    pub comment: String,
    pub icon: Option<String>,
    pub executable: String,
    pub args: Vec<String>,
    pub source: PathBuf,
}

impl DiscoveredApp {
    pub fn launch(&self) -> std::io::Result<std::process::Child> {
        Command::new(&self.executable).args(&self.args).spawn()
    }

    pub fn matches(&self, query: &str) -> bool {
        let query = query.to_lowercase();
        self.name.to_lowercase().contains(&query)
            || self.id.to_lowercase().contains(&query)
            || self.comment.to_lowercase().contains(&query)
    }
}

/// Discover visible XDG application entries. Earlier data directories win,
/// matching the XDG user-over-system precedence when paths are ordered correctly.
pub fn discover() -> Vec<DiscoveredApp> {
    let mut directories = data_directories()
        .into_iter()
        .map(|directory| directory.join("applications"))
        .collect::<Vec<_>>();
    // Flatpak exports are not present in every XDG_DATA_DIRS configuration.
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        directories.push(home.join(".local/share/flatpak/exports/share/applications"));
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
    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    apps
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
        || values.get("Terminal").is_some_and(|value| value == "true")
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
    let raw_exec = values.get("Exec")?;
    let mut argv = parse_exec(raw_exec, &name, path)?;
    if argv.is_empty() {
        return None;
    }
    let executable = argv.remove(0);
    if let Some(try_exec) = values.get("TryExec") {
        if !program_exists(try_exec) {
            return None;
        }
    }
    if !program_exists(&executable) {
        return None;
    }

    Some(DiscoveredApp {
        id,
        name,
        comment: values.get("Comment").cloned().unwrap_or_default(),
        icon: values.get("Icon").cloned(),
        executable,
        args: argv,
        source: path.to_path_buf(),
    })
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

/// Parse the desktop-entry Exec grammar's quoting and common field codes.
/// File/URL placeholders are dropped because the launcher currently has no
/// document-open payload to substitute.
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
                // These require a file/URL activation context.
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
