use std::collections::BTreeSet;
use std::env;
use std::error::Error;
use std::fmt::Display;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use owo_colors::OwoColorize;
use rustyline::completion::{Completer, FilenameCompleter, Pair, extract_word};
use rustyline::error::ReadlineError;
use rustyline::highlight::Highlighter;
use rustyline::hint::{Hinter, HistoryHinter};
use rustyline::history::DefaultHistory;
use rustyline::validate::Validator;
use rustyline::{Context, Editor, Helper};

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
        "rice".to_owned(),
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
                match execute(line, &mut previous_directory, &mut editor)? {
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

#[derive(Default)]
struct CommandSpec {
    arguments: Vec<String>,
    stdin: Option<String>,
    stdout: Option<Redirection>,
    stderr: Option<Redirection>,
}

struct Redirection {
    path: String,
    append: bool,
}

fn execute(
    line: &str,
    previous_directory: &mut PathBuf,
    editor: &mut Editor<ShellHelper, DefaultHistory>,
) -> Result<ShellAction, Box<dyn Error>> {
    let pipelines = match parse_shell_line(line) {
        Ok(pipelines) => pipelines,
        Err(error) => {
            eprintln!("{} {error}", "parse error:".red().bold());
            return Ok(ShellAction::Continue);
        }
    };

    for mut pipeline in pipelines {
        if pipeline.len() == 1 {
            let command = &pipeline[0];
            if command.stdin.is_none() && command.stdout.is_none() && command.stderr.is_none() {
                if let Some(action) =
                    execute_builtin(&command.arguments, previous_directory, editor)?
                {
                    if matches!(action, ShellAction::Exit) {
                        return Ok(ShellAction::Exit);
                    }
                    continue;
                }
            }
        }

        if pipeline.iter().any(|command| {
            command
                .arguments
                .first()
                .is_some_and(|name| is_builtin(name))
        }) {
            eprintln!(
                "{} built-ins currently run as standalone commands",
                "shell:".yellow().bold()
            );
            continue;
        }

        let mut missing_command = false;
        for specification in &mut pipeline {
            let Some(name) = specification.arguments.first_mut() else {
                continue;
            };
            if command_exists(name) {
                continue;
            }

            let missing = name.clone();
            let Some(suggestion) = suggest_command(&missing) else {
                eprintln!(
                    "{} command '{}' was not found",
                    "oursh:".red().bold(),
                    missing
                );
                missing_command = true;
                break;
            };

            let prompt = format!(
                "{} command '{}' was not found. Did you mean '{}'? [Y/n] ",
                "oursh:".red().bold(),
                missing.yellow(),
                suggestion.green().bold()
            );
            match editor.readline(&prompt) {
                Ok(answer)
                    if answer.trim().is_empty()
                        || matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") =>
                {
                    *name = suggestion;
                }
                Ok(_) => {
                    println!("Command cancelled.");
                    missing_command = true;
                    break;
                }
                Err(ReadlineError::Interrupted | ReadlineError::Eof) => {
                    println!("Command cancelled.");
                    missing_command = true;
                    break;
                }
                Err(error) => {
                    eprintln!("{} {error}", "input error:".red().bold());
                    missing_command = true;
                    break;
                }
            }
        }
        if missing_command {
            continue;
        }

        if let Err(error) = run_pipeline(&pipeline) {
            eprintln!("{} {error}", "command failed:".red().bold());
        }
    }

    Ok(ShellAction::Continue)
}

fn execute_builtin(
    arguments: &[String],
    previous_directory: &mut PathBuf,
    editor: &mut Editor<ShellHelper, DefaultHistory>,
) -> Result<Option<ShellAction>, Box<dyn Error>> {
    let Some(command) = arguments.first().map(String::as_str) else {
        return Ok(None);
    };

    match command {
        "exit" | "quit" => return Ok(Some(ShellAction::Exit)),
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
        }
        "pwd" => println!("{}", env::current_dir()?.display()),
        "clear" => {
            print!("\x1b[2J\x1b[H");
            let _ = std::io::stdout().flush();
        }
        "help" => print_help(),
        "rice" => execute_rice(arguments, editor)?,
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
        }
        _ => return Ok(None),
    }

    Ok(Some(ShellAction::Continue))
}

fn rice_assets_directory() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(path) = env::var_os("TERMINAL_RICE_DIR") {
        candidates.push(PathBuf::from(path));
    }
    if let Ok(executable) = env::current_exe() {
        if let Some(directory) = executable.parent() {
            candidates.push(directory.join("rices"));
            candidates.push(directory.join("../share/terminal/rices"));
        }
    }
    if let Ok(directory) = env::current_dir() {
        candidates.push(directory.join("rices"));
    }
    candidates
        .into_iter()
        .find(|directory| directory.join("catalog.json").is_file())
}

fn tuios_command() -> Option<PathBuf> {
    if let Ok(executable) = env::current_exe() {
        if let Some(directory) = executable.parent() {
            #[cfg(target_os = "windows")]
            let name = "tuios.exe";
            #[cfg(not(target_os = "windows"))]
            let name = "tuios";
            let bundled = directory.join(name);
            if bundled.is_file() {
                return Some(bundled);
            }
        }
    }
    command_exists("tuios").then(|| PathBuf::from("tuios"))
}

fn execute_rice(
    arguments: &[String],
    editor: &mut Editor<ShellHelper, DefaultHistory>,
) -> Result<(), Box<dyn Error>> {
    let Some(action) = arguments.get(1).map(String::as_str) else {
        println!(
            "Usage: rice pick | rice list | rice apply <preset-id> | rice current | rice remove"
        );
        return Ok(());
    };

    if action == "gallery" || action == "pick" {
        let gallery = env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .map(|d| {
                #[cfg(target_os = "windows")]
                let n = "rice-gallery.exe";
                #[cfg(not(target_os = "windows"))]
                let n = "rice-gallery";
                d.join(n)
            })
            .filter(|p| p.is_file())
            .unwrap_or_else(|| PathBuf::from("rice-gallery"));
        let status = Command::new(gallery).status()?;
        if !status.success() {
            eprintln!("Rice Gallery exited with an error.");
        }
        return Ok(());
    }

    if action == "pick" {
        let Some(directory) = rice_assets_directory() else {
            eprintln!(
                "Rice catalog not found. This installation may not include the offline preset pack."
            );
            return Ok(());
        };
        let catalog: serde_json::Value =
            serde_json::from_slice(&std::fs::read(directory.join("catalog.json"))?)?;
        let Some(presets) = catalog.get("presets").and_then(serde_json::Value::as_array) else {
            eprintln!("Rice catalog is invalid: no preset list.");
            return Ok(());
        };
        println!("{}", "Choose a rice".bold().cyan());
        for (index, preset) in presets.iter().enumerate() {
            let name = preset
                .get("name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("Unnamed");
            let id = preset
                .get("id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("unknown");
            let appearance = preset
                .get("appearance")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("unknown");
            println!(
                "  {:>2}. {}  {}  [{}]",
                index + 1,
                name.bold(),
                id.green(),
                appearance
            );
        }
        let answer =
            match editor.readline("Apply which preset? Enter a number or ID (blank cancels): ") {
                Ok(answer) => answer.trim().to_owned(),
                Err(ReadlineError::Interrupted | ReadlineError::Eof) => return Ok(()),
                Err(error) => return Err(Box::new(error)),
            };
        if answer.is_empty() {
            println!("Cancelled.");
            return Ok(());
        }
        let selected_id = answer
            .parse::<usize>()
            .ok()
            .and_then(|number| number.checked_sub(1))
            .and_then(|index| presets.get(index))
            .and_then(|preset| preset.get("id"))
            .and_then(serde_json::Value::as_str)
            .or_else(|| {
                presets
                    .iter()
                    .find(|preset| {
                        preset.get("id").and_then(serde_json::Value::as_str)
                            == Some(answer.as_str())
                    })
                    .and_then(|preset| preset.get("id"))
                    .and_then(serde_json::Value::as_str)
            });
        let Some(selected_id) = selected_id else {
            eprintln!("Unknown selection. Run 'rice list' to see preset IDs.");
            return Ok(());
        };
        return execute_rice(
            &[
                "rice".to_owned(),
                "apply".to_owned(),
                selected_id.to_owned(),
            ],
            editor,
        );
    }

    if action == "list" {
        let Some(directory) = rice_assets_directory() else {
            eprintln!(
                "Rice catalog not found. This installation may not include the offline preset pack."
            );
            return Ok(());
        };
        let catalog: serde_json::Value =
            serde_json::from_slice(&std::fs::read(directory.join("catalog.json"))?)?;
        println!("{}", "Available rices".bold().cyan());
        if let Some(presets) = catalog.get("presets").and_then(serde_json::Value::as_array) {
            for preset in presets {
                let name = preset
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("Unnamed");
                let id = preset
                    .get("id")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("unknown");
                let description = preset
                    .get("tagline")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                let appearance = preset
                    .get("appearance")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("unknown");
                println!(
                    "  {}  {}  [{}] — {}",
                    id.green(),
                    name.bold(),
                    appearance,
                    description
                );
            }
        }
        return Ok(());
    }

    let Some(tuios) = tuios_command() else {
        eprintln!("TUIOS CLI was not found. Run this inside the bundled app or add tuios to PATH.");
        return Ok(());
    };

    match action {
        "apply" => {
            let Some(id) = arguments.get(2) else {
                eprintln!("Usage: rice apply <preset-id>");
                return Ok(());
            };
            let Some(directory) = rice_assets_directory() else {
                eprintln!(
                    "Rice catalog not found. This installation may not include the offline preset pack."
                );
                return Ok(());
            };
            let catalog: serde_json::Value =
                serde_json::from_slice(&std::fs::read(directory.join("catalog.json"))?)?;
            let preset = catalog
                .get("presets")
                .and_then(serde_json::Value::as_array)
                .and_then(|presets| {
                    presets.iter().find(|preset| {
                        preset.get("id").and_then(serde_json::Value::as_str) == Some(id.as_str())
                    })
                });
            let Some(preset) = preset else {
                eprintln!("Unknown rice '{id}'. Run 'rice list' to see available presets.");
                return Ok(());
            };
            let Some(file) = preset.get("file").and_then(serde_json::Value::as_str) else {
                eprintln!("The rice catalog entry has no preset file.");
                return Ok(());
            };
            let root = directory.canonicalize()?;
            let look = directory.join(file).canonicalize()?;
            if look.parent() != Some(root.as_path())
                || look.extension().and_then(|ext| ext.to_str()) != Some("toml")
            {
                eprintln!("Refusing a rice path outside the bundled preset directory.");
                return Ok(());
            }
            let status = Command::new(tuios)
                .args(["look", "apply"])
                .arg(look)
                .status()?;
            if !status.success() {
                eprintln!(
                    "TUIOS did not apply the rice. Its own validation and confirmation flow was preserved."
                );
            }
        }
        "current" => {
            let status = Command::new(tuios).args(["look", "show"]).status()?;
            if !status.success() {
                eprintln!("Could not read the active look.");
            }
        }
        "remove" => {
            let status = Command::new(tuios).args(["look", "remove"]).status()?;
            if !status.success() {
                eprintln!("Could not remove the active look.");
            }
        }
        _ => println!(
            "Usage: rice pick | rice list | rice apply <preset-id> | rice current | rice remove"
        ),
    }
    Ok(())
}

fn is_builtin(name: &str) -> bool {
    matches!(
        name,
        "cd" | "pwd" | "clear" | "export" | "help" | "rice" | "exit" | "quit"
    )
}

/// Find one clear, close match among commands available in PATH.
/// Ambiguous matches are intentionally not guessed.
fn suggest_command(command: &str) -> Option<String> {
    suggest_command_from(command, available_commands())
}

fn suggest_command_from(command: &str, candidates: Vec<String>) -> Option<String> {
    let mut matches = candidates
        .into_iter()
        .map(|candidate| {
            (
                usize::from(!is_adjacent_transposition(command, &candidate)),
                edit_distance(command, &candidate),
                candidate,
            )
        })
        .filter(|(_, distance, _)| *distance <= 2)
        .collect::<Vec<_>>();
    matches.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then_with(|| left.1.cmp(&right.1))
            .then_with(|| left.2.cmp(&right.2))
    });
    let best = matches.first()?;
    if matches
        .get(1)
        .is_some_and(|next| next.0 == best.0 && next.1 == best.1)
    {
        return None;
    }
    Some(best.2.clone())
}

fn is_adjacent_transposition(left: &str, right: &str) -> bool {
    let left = left.chars().collect::<Vec<_>>();
    let right = right.chars().collect::<Vec<_>>();
    if left.len() != right.len() {
        return false;
    }

    let differences = left
        .iter()
        .zip(&right)
        .enumerate()
        .filter_map(|(index, (left, right))| (left != right).then_some(index))
        .collect::<Vec<_>>();

    matches!(
        differences.as_slice(),
        [first, second]
            if *second == *first + 1
                && left[*first] == right[*second]
                && left[*second] == right[*first]
    )
}

fn edit_distance(left: &str, right: &str) -> usize {
    let right = right.chars().collect::<Vec<_>>();
    let mut previous = (0..=right.len()).collect::<Vec<_>>();
    for (row, left_char) in left.chars().enumerate() {
        let mut current = vec![row + 1; right.len() + 1];
        for (column, right_char) in right.iter().enumerate() {
            current[column + 1] = (previous[column + 1] + 1)
                .min(current[column] + 1)
                .min(previous[column] + usize::from(left_char != *right_char));
        }
        previous = current;
    }
    previous[right.len()]
}

fn command_exists(command: &str) -> bool {
    let path = Path::new(command);
    if path.components().count() > 1 {
        return path.is_file();
    }
    env::var_os("PATH")
        .into_iter()
        .flat_map(|paths| env::split_paths(&paths).collect::<Vec<_>>())
        .any(|directory| directory.join(command).is_file())
}

fn parse_shell_line(line: &str) -> Result<Vec<Vec<CommandSpec>>, String> {
    let tokens = lex_shell_line(line)?;
    if tokens.is_empty() {
        return Ok(Vec::new());
    }

    let mut pipelines = Vec::new();
    let mut pipeline = Vec::new();
    let mut command = CommandSpec::default();
    let mut index = 0;

    while index < tokens.len() {
        let token = tokens[index].as_str();
        match token {
            "|" | ";" => {
                if command.arguments.is_empty() {
                    return Err("expected a command before the operator".to_owned());
                }
                pipeline.push(std::mem::take(&mut command));
                if token == ";" {
                    pipelines.push(std::mem::take(&mut pipeline));
                }
            }
            ">" | ">>" | "<" | "2>" | "2>>" => {
                index += 1;
                let Some(path) = tokens.get(index) else {
                    return Err(format!("expected a file after {token}"));
                };
                if is_shell_operator(path) {
                    return Err(format!("expected a file after {token}"));
                }
                match token {
                    "<" => {
                        if command.stdin.replace(path.clone()).is_some() {
                            return Err("duplicate input redirection".to_owned());
                        }
                    }
                    ">" | ">>" => {
                        if command
                            .stdout
                            .replace(Redirection {
                                path: path.clone(),
                                append: token == ">>",
                            })
                            .is_some()
                        {
                            return Err("duplicate output redirection".to_owned());
                        }
                    }
                    "2>" | "2>>" => {
                        if command
                            .stderr
                            .replace(Redirection {
                                path: path.clone(),
                                append: token == "2>>",
                            })
                            .is_some()
                        {
                            return Err("duplicate error redirection".to_owned());
                        }
                    }
                    _ => unreachable!(),
                }
            }
            _ => command.arguments.push(token.to_owned()),
        }
        index += 1;
    }

    if command.arguments.is_empty() {
        if !pipeline.is_empty() {
            return Err("expected a command after the pipe".to_owned());
        }
        if !pipelines.is_empty() {
            return Ok(pipelines);
        }
        return Err("expected a command".to_owned());
    }
    pipeline.push(command);
    pipelines.push(pipeline);
    Ok(pipelines)
}

fn is_shell_operator(token: &str) -> bool {
    matches!(token, "|" | ";" | ">" | ">>" | "<" | "2>" | "2>>")
}

fn lex_shell_line(line: &str) -> Result<Vec<String>, String> {
    lex_shell_line_with(line, |name| env::var(name).ok())
}

fn lex_shell_line_with<F>(line: &str, mut lookup: F) -> Result<Vec<String>, String>
where
    F: FnMut(&str) -> Option<String>,
{
    let characters = line.chars().collect::<Vec<_>>();
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut started = false;
    let mut quote = None;
    let mut index = 0;

    while index < characters.len() {
        let character = characters[index];

        if let Some(active_quote) = quote {
            if character == active_quote {
                quote = None;
                index += 1;
                continue;
            }
            if active_quote == '"' && character == char::from(92) {
                index += 1;
                if let Some(next) = characters.get(index) {
                    current.push(*next);
                    started = true;
                    index += 1;
                } else {
                    current.push(char::from(92));
                }
                continue;
            }
            if active_quote == '"' && character == '$' {
                if let Some((value, next_index)) = expand_variable(&characters, index, &mut lookup)
                {
                    current.push_str(&value);
                    started = true;
                    index = next_index;
                    continue;
                }
            }
            current.push(character);
            started = true;
            index += 1;
            continue;
        }

        if character.is_whitespace() {
            if started {
                tokens.push(std::mem::take(&mut current));
                started = false;
            }
            index += 1;
            continue;
        }

        if character == char::from(92) {
            index += 1;
            if let Some(next) = characters.get(index) {
                current.push(*next);
                started = true;
                index += 1;
            } else {
                current.push(char::from(92));
                started = true;
            }
            continue;
        }

        if character == char::from(39) || character == '"' {
            quote = Some(character);
            started = true;
            index += 1;
            continue;
        }

        if character == '$' {
            if let Some((value, next_index)) = expand_variable(&characters, index, &mut lookup) {
                current.push_str(&value);
                started = true;
                index = next_index;
                continue;
            }
            current.push('$');
            started = true;
            index += 1;
            continue;
        }

        if character == '~' && !started {
            let at_word_end = match characters.get(index + 1) {
                None => true,
                Some(next) => next.is_whitespace() || matches!(*next, '/' | '|' | ';' | '<' | '>'),
            };
            if at_word_end {
                if let Some(home) = lookup("HOME") {
                    current.push_str(&home);
                    started = true;
                    index += 1;
                    continue;
                }
            }
        }

        if character == '2' && !started && characters.get(index + 1) == Some(&'>') {
            if characters.get(index + 2) == Some(&'>') {
                tokens.push("2>>".to_owned());
                index += 3;
            } else {
                tokens.push("2>".to_owned());
                index += 2;
            }
            continue;
        }

        if matches!(character, '|' | '>' | '<' | ';') {
            if started {
                tokens.push(std::mem::take(&mut current));
                started = false;
            }
            if character == '>' && characters.get(index + 1) == Some(&'>') {
                tokens.push(">>".to_owned());
                index += 2;
            } else {
                tokens.push(character.to_string());
                index += 1;
            }
            continue;
        }

        current.push(character);
        started = true;
        index += 1;
    }

    if quote.is_some() {
        return Err("unmatched quote".to_owned());
    }
    if started {
        tokens.push(current);
    }
    Ok(tokens)
}

fn expand_variable<F>(characters: &[char], start: usize, lookup: &mut F) -> Option<(String, usize)>
where
    F: FnMut(&str) -> Option<String>,
{
    if characters.get(start + 1) == Some(&'{') {
        let end = (start + 2..characters.len()).find(|index| characters[*index] == '}')?;
        let name = characters[start + 2..end]
            .iter()
            .copied()
            .collect::<String>();
        if !valid_variable_name(&name) {
            return None;
        }
        return Some((lookup(&name).unwrap_or_default(), end + 1));
    }

    let first = *characters.get(start + 1)?;
    if !first.is_ascii_alphabetic() && first != '_' {
        return None;
    }
    let mut end = start + 2;
    while characters
        .get(end)
        .is_some_and(|character| character.is_ascii_alphanumeric() || *character == '_')
    {
        end += 1;
    }
    let name = characters[start + 1..end]
        .iter()
        .copied()
        .collect::<String>();
    Some((lookup(&name).unwrap_or_default(), end))
}

fn run_pipeline(pipeline: &[CommandSpec]) -> Result<(), Box<dyn Error>> {
    for (index, command) in pipeline.iter().enumerate() {
        if command.arguments.is_empty() {
            return Err("empty command in pipeline".into());
        }
        if index > 0 && command.stdin.is_some() {
            return Err("input redirection is only supported on the first pipeline command".into());
        }
        if index + 1 < pipeline.len() && command.stdout.is_some() {
            return Err("output redirection is only supported on the last pipeline command".into());
        }
    }

    let mut children: Vec<std::process::Child> = Vec::new();
    let mut previous_stdout: Option<Stdio> = None;
    for (index, specification) in pipeline.iter().enumerate() {
        let mut command = Command::new(&specification.arguments[0]);
        command.args(&specification.arguments[1..]);

        let stdin = if let Some(path) = &specification.stdin {
            Stdio::from(File::open(path)?)
        } else if let Some(stdout) = previous_stdout.take() {
            stdout
        } else {
            Stdio::inherit()
        };
        command.stdin(stdin);

        let stdout = if let Some(redirection) = &specification.stdout {
            Stdio::from(open_output(redirection)?)
        } else if index + 1 < pipeline.len() {
            Stdio::piped()
        } else {
            Stdio::inherit()
        };
        command.stdout(stdout);

        let stderr = if let Some(redirection) = &specification.stderr {
            Stdio::from(open_output(redirection)?)
        } else {
            Stdio::inherit()
        };
        command.stderr(stderr);

        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                for running in &mut children {
                    let _ = running.kill();
                    let _ = running.wait();
                }
                return Err(Box::new(error));
            }
        };
        previous_stdout = child.stdout.take().map(Stdio::from);
        children.push(child);
    }

    for child in &mut children {
        let status = child.wait()?;
        if !status.success() {
            if let Some(code) = status.code() {
                eprintln!(
                    "{} process exited with status {code}",
                    "notice:".yellow().bold()
                );
            }
        }
    }
    Ok(())
}

fn open_output(redirection: &Redirection) -> std::io::Result<File> {
    if redirection.append {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&redirection.path)
    } else {
        File::create(&redirection.path)
    }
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
        "{}\n  {}  {}  {}\n  {}  {}  {}\n  {}\n  {}\n",
        "Built-ins".bold().cyan(),
        "cd [dir]".green(),
        "pwd".green(),
        "clear".green(),
        "export NAME=value".green(),
        "help".green(),
        "rice gallery".green(),
        "exit".green(),
        "Other commands are launched as external programs."
    );
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_a_unique_close_command_without_auto_correcting() {
        let candidates = vec![
            "sh".to_owned(),
            "ls".to_owned(),
            "less".to_owned(),
            "git".to_owned(),
        ];
        assert_eq!(
            suggest_command_from("sl", candidates),
            Some("ls".to_owned())
        );
    }

    #[test]
    fn bundled_rice_catalog_has_unique_entries_and_existing_look_files() {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("rices");
        let catalog: serde_json::Value =
            serde_json::from_str(include_str!("../../rices/catalog.json"))
                .expect("valid rice catalog");
        let presets = catalog["presets"].as_array().expect("preset array");
        assert!(
            presets.len() >= 20,
            "expected a substantial starter collection"
        );
        let mut ids = BTreeSet::new();
        for preset in presets {
            let id = preset["id"].as_str().expect("preset id");
            let file = preset["file"].as_str().expect("preset file");
            assert!(ids.insert(id), "duplicate rice id: {id}");
            assert!(directory.join(file).is_file(), "missing rice file: {file}");
        }
    }

    #[test]
    fn prompt_segments_mark_ansi_sequences_as_non_printing() {
        let segment = prompt_segment("colored");
        assert!(segment.starts_with("\x01"));
        assert!(segment.ends_with("\x02"));
        assert!(segment.contains("colored"));
    }
}

#[cfg(test)]
mod shell_parser_tests {
    use super::*;

    #[test]
    fn parses_pipelines_and_output_redirection() {
        let parsed =
            parse_shell_line(r#"printf "a|b" | tr a-z A-Z > result.txt"#).expect("parse pipeline");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].len(), 2);
        assert_eq!(
            parsed[0][0].arguments,
            vec!["printf".to_owned(), "a|b".to_owned()]
        );
        assert_eq!(
            parsed[0][1].arguments,
            vec!["tr".to_owned(), "a-z".to_owned(), "A-Z".to_owned()]
        );
        let output = parsed[0][1].stdout.as_ref().expect("output redirect");
        assert_eq!(output.path, "result.txt");
        assert!(!output.append);
    }

    #[test]
    fn parses_input_error_append_and_command_sequences() {
        let parsed = parse_shell_line("cat < input.txt 2>> errors.log ; pwd")
            .expect("parse redirections and sequence");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0][0].stdin.as_deref(), Some("input.txt"));
        let errors = parsed[0][0].stderr.as_ref().expect("error redirect");
        assert_eq!(errors.path, "errors.log");
        assert!(errors.append);
        assert_eq!(parsed[1][0].arguments, vec!["pwd".to_owned()]);
    }

    #[test]
    fn rejects_a_trailing_pipeline_operator() {
        assert!(parse_shell_line("printf hello |").is_err());
    }

    #[test]
    fn expands_variables_respecting_quotes_and_escaped_dollars() {
        let tokens = lex_shell_line_with(r#"echo "$HOME" '$HOME' \$HOME ${HOME}"#, |name| {
            (name == "HOME").then(|| "/home/test user".to_owned())
        })
        .expect("lex variable expansions");

        assert_eq!(
            tokens,
            vec![
                "echo".to_owned(),
                "/home/test user".to_owned(),
                "$HOME".to_owned(),
                "$HOME".to_owned(),
                "/home/test user".to_owned(),
            ]
        );
    }

    #[test]
    fn expands_tilde_without_reparsing_operator_characters_in_values() {
        let tokens = lex_shell_line_with(r#"cat ~/file "~/literal" $PIPE"#, |name| match name {
            "HOME" => Some("/home/test".to_owned()),
            "PIPE" => Some("left|right".to_owned()),
            _ => None,
        })
        .expect("lex home and pipe value");

        assert_eq!(
            tokens,
            vec![
                "cat".to_owned(),
                "/home/test/file".to_owned(),
                "~/literal".to_owned(),
                "left|right".to_owned(),
            ]
        );
    }

    #[test]
    fn executes_input_redirection_pipeline_and_output_redirection() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static NEXT_TEST_FILE: AtomicUsize = AtomicUsize::new(0);
        let base = env::temp_dir().join(format!(
            "oursh-pipeline-{}-{}",
            std::process::id(),
            NEXT_TEST_FILE.fetch_add(1, Ordering::Relaxed)
        ));
        let input = base.with_extension("in");
        let output = base.with_extension("out");
        std::fs::write(&input, "hello").expect("write pipeline input");

        let line = format!(
            "cat < {} | tr a-z A-Z > {}",
            input.display(),
            output.display()
        );
        let parsed = parse_shell_line(&line).expect("parse executable pipeline");
        run_pipeline(&parsed[0]).expect("run pipeline");

        assert_eq!(
            std::fs::read_to_string(&output).expect("read pipeline output"),
            "HELLO"
        );
        let _ = std::fs::remove_file(input);
        let _ = std::fs::remove_file(output);
    }
}
