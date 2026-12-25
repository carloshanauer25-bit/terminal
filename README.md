# terminal

A native terminal emulator written in Rust, with a bundled shell called **oursh** and the beginning of a terminal-first desktop environment.

Linux is the first target. The long-term goal is a polished application environment that can initially run as a normal window on an existing desktop such as Niri, without replacing or modifying the user's current session.

## Project status

**Early development — experimental.**

The project includes:
- A terminal screen model, incremental VT parser, and PTY session layer.
- A native winit terminal frontend with a wgpu-backed surface and GPU glyph renderer.
- **oursh**, an interactive Rust shell with a two-line prompt, directory and Git context, persistent history, command/path completion, history suggestions, and starter built-ins.
- **Terminal Desktop**, an early native shell built with egui/eframe: navigation rail, app launcher, dock, four workspaces, and an in-process window manager. Its Terminal app window now starts a real PTY session and renders the terminal screen inside the desktop window.

## Running the applications

Build all binaries:

```sh
cargo build --bins
```

Run the standalone terminal:

```sh
cargo run --bin terminal
```

Run the shell:

```sh
cargo run --bin oursh
```

Run Terminal Desktop:

```sh
cargo run --bin terminal-desktop
```

Terminal Desktop currently runs as an ordinary application window. It does not replace Niri, change login sessions, install a compositor, or start automatically. Its app windows are drawn inside the desktop application's own surface; they are not separate native OS windows.

## oursh

oursh currently supports `cd`, `pwd`, `clear`, `export`, `help`, and `exit`, plus launching external programs. Tab completes built-in commands, executables found on `PATH`, and file paths; previous commands can be suggested from history. When a command is missing, oursh may suggest a close match and asks before executing it. It never silently rewrites an unknown command. Basic external-command pipelines (`|`), input/output redirection (`<`, `>`, `>>`, `2>`), command sequencing (`;`), and common DEC mouse tracking modes with SGR mouse reports, DEC focus reporting, and mouse-wheel scrollback navigation are supported. Built-ins still run standalone and cannot yet be pipeline stages or redirection targets. It is an early shell, not yet a drop-in replacement for Bash or Zsh; command substitution, scripting, and job control remain future work.

## Desktop direction

Terminal Desktop is being built as a host application, not as a replacement for the current desktop environment during early development.

The shell includes a navigation rail, search launcher, dock, four workspaces, and an internal window manager with open, focus, minimize, restore, close, and workspace assignment. Windows are movable and resizable inside the host surface. Use Ctrl+Alt+Left/Right to switch workspaces.

The Terminal app window now mounts the reusable terminal model and PTY directly inside the desktop window. It launches the bundled `oursh` executable when available (otherwise the configured system shell), forwards text and common special keys, resizes the PTY with the window, and renders cell foreground/background colors and the cursor. This is the first embedded application view; terminal selection, clipboard, mouse reporting, and complete VT input coverage still need work. Files, Browser, and Settings remain early UI shells. Arbitrary native applications are not yet rendered inside the desktop.

The next major proof is to mount the real terminal view on demand, then integrate one graphical application with responsive input without spawning a separate OS window. See [the architecture notes](docs/ARCHITECTURE.md).

### Reusing an established terminal core

A small adapter for [Rio-VT](https://github.com/raphamorim/rio/tree/v0.5.32/rio-vt) is included and covered by smoke tests. Rio-VT provides a mature VT state machine, grid, scrollback, selection, search, and graphics-protocol handling without imposing its renderer. The adapter is currently an evaluation/migration path; the app still uses the original screen/parser until the Rio-VT renderer bridge is complete and verified. See [third-party notices](THIRD_PARTY_NOTICES.md).

## Development

Requirements:
- Rust stable (edition 2024)
- A graphics environment supported by wgpu
- A system monospace font for the standalone terminal frontend
- Linux development packages required by winit/eframe (Wayland/X11 and graphics backend dependencies)

Run checks:

```sh
cargo fmt --all -- --check
cargo check --all-targets
cargo test --all-targets
```

## License

MIT. See [LICENSE](LICENSE).
