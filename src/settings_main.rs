use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::PathBuf;

const WIDGETS: [(&str, &str); 10] = [
    ("Workspace overview", "dashboard_workspace"),
    ("Open windows", "dashboard_windows"),
    ("System status", "dashboard_system"),
    ("Clock", "dashboard_clock"),
    ("Calendar", "dashboard_calendar"),
    ("System resources", "dashboard_resources"),
    ("Focus timer", "dashboard_focus"),
    ("Scratchpad", "dashboard_scratchpad"),
    ("Daily prompt", "dashboard_daily_prompt"),
    ("Terminal pet", "dashboard_terminal_pet"),
];

const ACCENTS: [&str; 5] = ["97beff", "a6d6aa", "c6a0f6", "f0bd7a", "f08f9b"];
const TEXT_COLORS: [&str; 3] = ["e7ecf5", "f4f1e8", "dce7ff"];
const PANELS: [&str; 3] = ["191f2a", "151923", "20202a"];
const BORDERS: [&str; 3] = ["2f3949", "34443c", "463b55"];

#[derive(Clone, Copy)]
enum Key {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Space,
    Save,
    Reset,
    MoveUp,
    MoveDown,
    Quit,
    Other,
}

struct RawTerminal {
    original: libc::termios,
}

impl RawTerminal {
    fn enter() -> io::Result<Self> {
        let mut original = unsafe { std::mem::zeroed::<libc::termios>() };
        if unsafe { libc::tcgetattr(libc::STDIN_FILENO, &mut original) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let mut raw = original;
        unsafe { libc::cfmakeraw(&mut raw) };
        if unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSAFLUSH, &raw) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { original })
    }
}

impl Drop for RawTerminal {
    fn drop(&mut self) {
        unsafe {
            libc::tcsetattr(libc::STDIN_FILENO, libc::TCSAFLUSH, &self.original);
        }
        let _ = write!(io::stdout(), "\x1b[0m\x1b[?25h\x1b[?1049l");
        let _ = io::stdout().flush();
    }
}

fn settings_path() -> PathBuf {
    let root = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"));
    root.join("terminal-desktop").join("settings.conf")
}

fn load_values(path: &PathBuf) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    if let Ok(contents) = fs::read_to_string(path) {
        for line in contents.lines() {
            if let Some((key, value)) = line.split_once('=') {
                values.insert(key.trim().to_owned(), value.to_owned());
            }
        }
    }
    values
}

fn value<'a>(values: &'a BTreeMap<String, String>, key: &str, fallback: &'a str) -> &'a str {
    values.get(key).map(String::as_str).unwrap_or(fallback)
}

fn widget_order(values: &BTreeMap<String, String>) -> Vec<&'static str> {
    let mut order = Vec::with_capacity(WIDGETS.len());
    if let Some(saved) = values.get("dashboard_order") {
        for key in saved.split(',') {
            if WIDGETS.iter().any(|(_, candidate)| *candidate == key) && !order.contains(&key) {
                if let Some((_, known_key)) =
                    WIDGETS.iter().find(|(_, candidate)| *candidate == key)
                {
                    order.push(*known_key);
                }
            }
        }
    }
    for (_, key) in WIDGETS {
        if !order.contains(&key) {
            order.push(key);
        }
    }
    order
}

fn number(values: &BTreeMap<String, String>, key: &str, fallback: usize) -> usize {
    values
        .get(key)
        .and_then(|v| v.parse().ok())
        .unwrap_or(fallback)
}

fn cycle(
    values: &mut BTreeMap<String, String>,
    key: &str,
    choices: &[&str],
    direction: i32,
    fallback: &str,
) {
    let current = value(values, key, fallback);
    let index = choices
        .iter()
        .position(|choice| *choice == current)
        .unwrap_or(0) as i32;
    let next = (index + direction).rem_euclid(choices.len() as i32) as usize;
    values.insert(key.to_owned(), choices[next].to_owned());
}

fn save_values(path: &PathBuf, values: &BTreeMap<String, String>) -> io::Result<()> {
    let parent = path.parent().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "settings path has no parent")
    })?;
    fs::create_dir_all(parent)?;
    let temporary = path.with_extension("conf.tmp");
    let contents = values
        .iter()
        .map(|(key, value)| format!("{key}={value}\n"))
        .collect::<String>();
    fs::write(&temporary, contents)?;
    fs::rename(temporary, path)
}

fn draw(values: &BTreeMap<String, String>, selected: usize, status: &str) -> io::Result<()> {
    let mut out = io::stdout();
    write!(out, "\x1b[?1049h\x1b[?25l\x1b[H\x1b[2J")?;
    writeln!(
        out,
        "\x1b[38;2;151;190;255m┌─ TERMINAL / SETTINGS ─────────────────────────────────────────────────────┐\x1b[0m"
    )?;
    writeln!(
        out,
        "│  SYSTEM CONFIGURATION                                                     │"
    )?;
    writeln!(
        out,
        "│  ← → change · Space toggle · [ ] reorder widgets · S save · Q quit          │"
    )?;
    writeln!(
        out,
        "├───────────────────────────────────────────────────────────────────────────┤"
    )?;

    let order = widget_order(values);
    let rows = 8 + WIDGETS.len();
    for index in 0..rows {
        let marker = if selected == index {
            "\x1b[38;2;166;214;170m›\x1b[0m"
        } else {
            " "
        };
        let line = match index {
            0 => format!(
                "Workspace count       [{}]",
                number(values, "workspace_count", 4).clamp(2, 8)
            ),
            1 => format!(
                "Dashboard grid        [{} columns]",
                number(values, "dashboard_columns", 4).clamp(1, 5)
            ),
            2 => format!(
                "Font family           [{}]",
                value(values, "dashboard_font", "mono")
            ),
            3 => format!(
                "Font size             [{} px]",
                value(values, "dashboard_font_size", "13")
            ),
            4 => format!(
                "Accent color           [#{}]",
                value(values, "dashboard_accent", "97beff")
            ),
            5 => format!(
                "Text color             [#{}]",
                value(values, "dashboard_text", "e7ecf5")
            ),
            6 => format!(
                "Panel color            [#{}]",
                value(values, "dashboard_panel", "191f2a")
            ),
            7 => format!(
                "Border color           [#{}]",
                value(values, "dashboard_border", "2f3949")
            ),
            widget_index => {
                let key = order[widget_index - 8];
                let label = WIDGETS
                    .iter()
                    .find(|(_, candidate)| *candidate == key)
                    .map(|(label, _)| *label)
                    .unwrap_or(key);
                let enabled = value(
                    values,
                    key,
                    if key == "dashboard_calendar" {
                        "false"
                    } else {
                        "true"
                    },
                ) == "true";
                format!("{label:<22} [{}]", if enabled { "ON " } else { "OFF" })
            }
        };
        if selected == index {
            writeln!(
                out,
                "│ {marker} \x1b[1;38;2;231;236;245m{line:<69}\x1b[0m │"
            )?;
        } else {
            writeln!(out, "│ {marker} {line:<69} │")?;
        }
    }

    writeln!(
        out,
        "├───────────────────────────────────────────────────────────────────────────┤"
    )?;
    writeln!(out, "│  {status:<73}│")?;
    writeln!(
        out,
        "│  Tip: use ← → on color rows to cycle palettes. [ / ] moves selected widgets.│"
    )?;
    writeln!(
        out,
        "└───────────────────────────────────────────────────────────────────────────┘"
    )?;
    out.flush()
}

fn read_key(stdin: &mut impl Read) -> io::Result<Key> {
    let mut byte = [0_u8; 1];
    stdin.read_exact(&mut byte)?;
    Ok(match byte[0] {
        b'\r' | b'\n' => Key::Enter,
        b' ' => Key::Space,
        b's' | b'S' => Key::Save,
        b'r' | b'R' => Key::Reset,
        b'[' => Key::MoveUp,
        b']' => Key::MoveDown,
        b'q' | b'Q' => Key::Quit,
        0x1b => {
            let mut sequence = [0_u8; 2];
            stdin.read_exact(&mut sequence)?;
            if sequence[0] == b'[' {
                match sequence[1] {
                    b'A' => Key::Up,
                    b'B' => Key::Down,
                    b'C' => Key::Right,
                    b'D' => Key::Left,
                    _ => Key::Other,
                }
            } else {
                Key::Other
            }
        }
        _ => Key::Other,
    })
}

fn adjust(values: &mut BTreeMap<String, String>, selected: usize, direction: i32) {
    match selected {
        0 => {
            let next = (number(values, "workspace_count", 4) as i32 + direction).clamp(2, 8);
            values.insert("workspace_count".into(), next.to_string());
        }
        1 => {
            let next = (number(values, "dashboard_columns", 4) as i32 + direction).clamp(1, 5);
            values.insert("dashboard_columns".into(), next.to_string());
        }
        2 => {
            let current = value(values, "dashboard_font", "mono");
            values.insert(
                "dashboard_font".into(),
                if current == "mono" {
                    "proportional"
                } else {
                    "mono"
                }
                .into(),
            );
        }
        3 => {
            let current = values
                .get("dashboard_font_size")
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(13);
            values.insert(
                "dashboard_font_size".into(),
                (current + direction).clamp(10, 22).to_string(),
            );
        }
        4 => cycle(values, "dashboard_accent", &ACCENTS, direction, "97beff"),
        5 => cycle(values, "dashboard_text", &TEXT_COLORS, direction, "e7ecf5"),
        6 => cycle(values, "dashboard_panel", &PANELS, direction, "191f2a"),
        7 => cycle(values, "dashboard_border", &BORDERS, direction, "2f3949"),
        widget_index => {
            let key = widget_order(values)[widget_index - 8];
            let enabled = value(
                values,
                key,
                if key == "dashboard_calendar" {
                    "false"
                } else {
                    "true"
                },
            ) == "true";
            values.insert(key.into(), (!enabled).to_string());
        }
    }
}

fn reorder_widget(values: &mut BTreeMap<String, String>, selected: usize, direction: i32) {
    if selected < 8 {
        return;
    }
    let mut order = widget_order(values);
    let index = selected - 8;
    let next = index as i32 + direction;
    if next < 0 || next >= order.len() as i32 {
        return;
    }
    order.swap(index, next as usize);
    values.insert("dashboard_order".into(), order.join(","));
}

fn run() -> io::Result<()> {
    let path = settings_path();
    let mut values = load_values(&path);
    let _raw = RawTerminal::enter()?;
    let mut stdin = io::stdin().lock();
    let mut selected = 0_usize;
    let mut status = "Ready · settings are shared with the desktop dashboard".to_owned();
    loop {
        draw(&values, selected, &status)?;
        match read_key(&mut stdin)? {
            Key::Up => selected = selected.saturating_sub(1),
            Key::Down => selected = (selected + 1).min(7 + WIDGETS.len()),
            Key::Left => {
                adjust(&mut values, selected, -1);
                status = "Changed · press S to save".into();
            }
            Key::Right | Key::Enter | Key::Space => {
                adjust(&mut values, selected, 1);
                status = "Changed · press S to save".into();
            }
            Key::Save => match save_values(&path, &values) {
                Ok(()) => status = "Saved · dashboard settings updated on disk".into(),
                Err(error) => status = format!("Save failed: {error}"),
            },
            Key::MoveUp => {
                reorder_widget(&mut values, selected, -1);
                status = "Widget moved up · press S to save".into();
            }
            Key::MoveDown => {
                reorder_widget(&mut values, selected, 1);
                status = "Widget moved down · press S to save".into();
            }
            Key::Reset => {
                values.insert("dashboard_font".into(), "mono".into());
                values.insert("dashboard_font_size".into(), "13".into());
                values.insert("dashboard_accent".into(), "97beff".into());
                values.insert("dashboard_text".into(), "e7ecf5".into());
                values.insert("dashboard_panel".into(), "191f2a".into());
                values.insert("dashboard_border".into(), "2f3949".into());
                status = "Appearance reset · press S to save".into();
            }
            Key::Quit => {
                save_values(&path, &values)?;
                break;
            }
            Key::Other => {}
        }
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("terminal-settings: {error}");
        std::process::exit(1);
    }
}
