use std::env;
use std::collections::BTreeSet;
use std::error::Error;
use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use owo_colors::OwoColorize;
use rustyline::completion::{Completer, FilenameCompleter, Pair, extract_word};
use rustyline::highlight::Highlighter;
use rustyline::hint::{Hinter, HistoryHinter};
use rustyline::validate::Validator;
use rustyline::{Context, Editor, Helper};
use rustyline::error::ReadlineError;
use rustyline::history::DefaultHistory;

#[derive(Default)]
struct ShellHelper {
    filename_completer: FilenameCompleter,
    history_hinter: HistoryHinter,
    commands: Vec<String>,
}

impl Default for ShellHelper {
    fn default() -> Self {
        Self {
            filename_completer: FilenameCompleter::new(),
            history_hinter: HistoryHinter {},
            commands: available_commands(),
        }
    }
}

impl Completer for ShellHelper {
    type Candidate = Pair;

    fn complete(
        &self,
        line: &str,
        pos: usize,
        context: &Context<'_>,
    ) -> Result<(usize, Vec<Pair>), ReadlineError> {
        let (start, word) = extract_word(line, pos, None, char::is_whitespace);
        if line[..start].trim().is_empty() {
            let candidates = self
                .commands
                .iter()
                .filter(|command| command.starts_with(word))
                .map(|command| Pair {
                    display: command.clone(),
                    replacement: command.clone(),
                })
                .collect::<Vec<_>>();
            if !candidates.is_empty() {
                return Ok((start, candidates));
            }
        }
        self.filename_completer.complete(line, pos, context)
    }
}

impl Hinter for ShellHelper {
    type Hint = String;

    fn hint(&self, line: &str, pos: usize, context: &Context<'_>) -> Option<Self::Hint> {
        self.history_hinter.hint(line, pos, context)
    }
}

impl Highlighter for ShellHelper {}
impl Validator for ShellHelper {}
impl Helper for ShellHelper {}

fn available_commands() -> Vec<String> {
    let mut commands = BTreeSet::from([
        "cd".to_owned(),
        "pwd".to_owned(),
        "clear".to_owned(),
        "export".to_owned(),
        "help".to_owned(),
        "exit".to_owned(),
        "quit".to_owned(),
    ]);

    if let Some(path) = env::var_os("PATH") {
        for directory in env::split_paths(&path) {
            let Ok(entries) = std::fs::read_dir(directory) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
                        commands.insert(name.to_owned());
                    }
                }
            }
        }
    }

    commands.into_iter().collect()
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut editor = Editor::<ShellHelper, DefaultHistory>::new()?;
    editor.set_helper(Some(ShellHelper::default()));
    let history_path = history_path();
    if let Some(path) = &history_path {
        let _ = editor.load_history(path);
    }

    print_banner();
    let mut previous_directory = env::current_dir()?;

    loop {
        let prompt = build_prompt();
        match editor.readline(&prompt) {
            Ok(line) => {
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                let _ = editor.add_history_entry(line);
                match execute(line, &mut previous_directory)? {
                    ShellAction::Continue => {}
                    ShellAction::Exit => break,
                }
            }
            Err(ReadlineError::Interrupted) => {
                println!();
            }
            Err(ReadlineError::Eof) => {
                println!();
                break;
            }
            Err(error) => {
                eprintln!("{} {error}", "error:".red().bold());
                break;
            }
        }
    }

    if let Some(path) = history_path {
        let _ = editor.save_history(&path);
    }
    Ok(())
}

enum ShellAction {
    Continue,
    Exit,
}

fn execute(line: &str, previous_directory: &mut PathBuf) -> Result<ShellAction, Box<dyn Error>> {
    let Some(arguments) = shlex::split(line) else {
        eprintln!("{} unmatched quote", "parse error:".red().bold());
        return Ok(ShellAction::Continue);
    };
    if arguments.is_empty() {
        return Ok(ShellAction::Continue);
    }

    match arguments[0].as_str() {
        "exit" | "quit" => return Ok(ShellAction::Exit),
        "cd" => {
            let target = arguments.get(1).map(String::as_str).unwrap_or("~");
            let destination = expand_home(target);
            let destination = if destination == Path::new("-") {
                previous_directory.clone()
            } else {
                destination
            };
            match env::current_dir() {
                Ok(current) => match env::set_current_dir(&destination) {
                    Ok(()) => {
                        *previous_directory = current;
                        if arguments.get(1).is_some_and(|value| value == "-") {
                            println!("{}", env::current_dir()?.display());
                        }
                    }
                    Err(error) => {
                        eprintln!("{} {}: {error}", "cd:".red().bold(), destination.display())
                    }
                },
                Err(error) => eprintln!("{} {error}", "cd:".red().bold()),
            }
            return Ok(ShellAction::Continue);
        }
        "pwd" => {
            println!("{}", env::current_dir()?.display());
            return Ok(ShellAction::Continue);
        }
        "clear" => {
            print!("\x1b[2J\x1b[H");
            return Ok(ShellAction::Continue);
        }
        "help" => {
            print_help();
            return Ok(ShellAction::Continue);
        }
        "export" => {
            if let Some((name, value)) = arguments.get(1).and_then(|arg| arg.split_once('=')) {
                if valid_variable_name(name) {
                    // SAFETY: the shell is single-threaded while mutating its environment.
                    unsafe { env::set_var(name, value) };
                } else {
                    eprintln!("{} invalid variable name: {name}", "export:".red().bold());
                }
            } else {
                eprintln!("usage: export NAME=value");
            }
            return Ok(ShellAction::Continue);
        }
        _ => {}
    }

    let mut command = Command::new(&arguments[0]);
    command
        .args(&arguments[1..])
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    match command.status() {
        Ok(status) if !status.success() => {
            if let Some(code) = status.code() {
                eprintln!(
                    "{} process exited with status {code}",
                    "notice:".yellow().bold()
                );
            }
        }
        Ok(_) => {}
        Err(error) => eprintln!(
            "{} {}: {error}",
            "command not found:".red().bold(),
            arguments[0]
        ),
    }
    Ok(ShellAction::Continue)
}

fn build_prompt() -> String {
    let user = env::var("USER")
        .or_else(|_| env::var("USERNAME"))
        .unwrap_or_else(|_| "user".into());
    let host = env::var("HOSTNAME")
        .or_else(|_| std::fs::read_to_string("/etc/hostname").map(|value| value.trim().to_owned()))
        .unwrap_or_else(|_| "machine".into());
    let current = env::current_dir().unwrap_or_else(|_| PathBuf::from("?"));
    let home = env::var_os("HOME").map(PathBuf::from);
    let shown_path = home
        .as_ref()
        .and_then(|home| current.strip_prefix(home).ok())
        .map(|relative| {
            if relative.as_os_str().is_empty() {
                "~".to_owned()
            } else {
                format!("~/{}", relative.display())
            }
        })
        .unwrap_or_else(|| current.display().to_string());

    let mut first_line = format!(
        "{} {} {} {}",
        prompt_segment("╭─".bright_black()),
        prompt_segment(format!("{user}@{host}").bold().cyan()),
        prompt_segment("in".bright_black()),
        prompt_segment(shown_path.bold().green()),
    );
    if let Some(branch) = git_branch(&current) {
        first_line.push_str(&format!(
            " {} {}",
            prompt_segment("on".bright_black()),
            prompt_segment(branch.magenta()),
        ));
    }

    format!(
        "{first_line}\n{} ",
        prompt_segment("╰─❯".bright_cyan().bold()),
    )
}

/// Mark ANSI styling as non-printing so the line editor keeps its cursor aligned.
fn prompt_segment(value: impl Display) -> String {
    format!("\x01{value}\x02")
}

fn git_branch(directory: &Path) -> Option<String> {
    let output = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(directory)
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let branch = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!branch.is_empty()).then_some(branch)
}

fn expand_home(path: &str) -> PathBuf {
    if path == "~" {
        return env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(path));
    }
    if let Some(rest) = path.strip_prefix("~/") {
        if let Some(home) = env::var_os("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(path)
}

fn history_path() -> Option<PathBuf> {
    env::var_os("HOME").map(|home| PathBuf::from(home).join(".oursh_history"))
}

fn valid_variable_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(ch) if ch == '_' || ch.is_ascii_alphabetic())
        && chars.all(|ch| ch == '_' || ch.is_ascii_alphanumeric())
}

fn print_banner() {
    println!(
        "\n{}  {}\n{}  {}\n",
        "◆".bright_cyan(),
        "oursh".bold().white(),
        "A small, thoughtful shell for your terminal.".bright_black(),
        "Type 'help' to see built-ins.".bright_black(),
    );
}

fn print_help() {
    println!(
        "{}\n  {}  {}  {}\n  {}  {}  {}\n  {}\n",
        "Built-ins".bold().cyan(),
        "cd [dir]".green(),
        "pwd".green(),
        "clear".green(),
        "export NAME=value".green(),
        "help".green(),
        "exit".green(),
        "Other commands are launched as external programs."
    );
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_segments_mark_ansi_sequences_as_non_printing() {
        let segment = prompt_segment("colored");
        assert!(segment.starts_with("\x01"));
        assert!(segment.ends_with("\x02"));
        assert!(segment.contains("colored"));
    }
}
