# terminal

A Rust terminal environment built around a terminal emulator, the `oursh` shell, and a customizable terminal-native desktop.

The goal is not to recreate a conventional graphical desktop environment inside a window. Terminal Desktop should make terminal computing more integrated, approachable, and customizable while keeping terminal applications at the center.

## Project status

**Early development — experimental. Linux is the first target.**

Current foundations:
- A reusable terminal model, VT parser, and PTY/session layer.
- A native terminal frontend.
- **oursh**, an interactive Rust shell with command completion, persistent history, built-ins, and basic pipelines/redirection.
- An experimental Terminal Desktop host with workspaces, a searchable application launcher, XDG-installed app discovery, an internal window model, and a PTY-backed terminal view.

The desktop prototype is intentionally incomplete. Its current host/UI framework is an implementation detail under evaluation, not the definition of the product.

## Product principles

1. **Terminal-native by default.** The desktop is a customizable TUI/dashboard, not a conventional DE with terminal-themed decoration.
2. **Reuse great terminal applications.** For example, the file manager should host Yazi in a managed terminal session rather than reinventing a graphical file manager. Settings and environment management should be native TUIs.
3. **Make it approachable.** Discoverable commands, a searchable launcher, sensible defaults, help, onboarding, and visual customization should make the environment easy to learn without requiring users to memorize everything.
4. **GUI compatibility is a major feature, not the core identity.** Steam, games, browsers, and other graphical applications should be easy to launch and manage. Where technically feasible, provide deeper window integration; otherwise use a clear external-app experience. Do not pretend arbitrary native windows can be embedded in a terminal surface.
5. **Agents are first-class tools.** Provide an integrated, permission-aware way to ask agents for help, run tasks, and interact with terminal tools.
6. **Keep the system safe to experiment with.** During early development, Terminal Desktop runs as an ordinary application on the existing desktop. It must not replace the user's compositor, alter login sessions, or enable autostart.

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

Terminal Desktop currently runs as an ordinary application window. It does not replace Niri, change login sessions, install a compositor, or start automatically.

## oursh

oursh currently supports `cd`, `pwd`, `clear`, `export`, `help`, and `exit`, plus launching external programs. Tab completes built-in commands, executables found on `PATH`, and file paths; previous commands can be suggested from history. When a command is missing, oursh may suggest a close match and asks before executing it. It never silently rewrites an unknown command. Basic external-command pipelines (`|`), input/output redirection (`<`, `>`, `>>`, `2>`), command sequencing (`;`), and common DEC mouse tracking modes with SGR mouse reports, DEC focus reporting, and mouse-wheel scrollback navigation are supported. Built-ins still run standalone and cannot yet be pipeline stages or redirection targets. It is an early shell, not yet a drop-in replacement for Bash or Zsh; command substitution, scripting, and job control remain future work.

## Desktop direction

The intended experience is a terminal-native workspace inspired by projects such as TUIOS: monospaced text, box-drawing borders, keyboard-first navigation, configurable layouts and palettes, and an uncluttered dashboard that can remain empty when no applications are open. Apps and terminal sessions should occupy the foreground; optional widgets and panels must remain configurable and secondary.

Applications should be registered through a common application model and launched according to their capabilities:
- **Embedded TUI apps:** run existing tools such as Yazi in managed PTY sessions inside desktop windows or panes.
- **Native Terminal Desktop tools:** purpose-built TUIs for settings, app discovery, workspace management, and agent interaction.
- **External GUI apps and games:** launch and supervise applications such as Steam using Linux desktop integration. Deeper window management/embedding is a separate platform capability and must be validated rather than assumed.

The current prototype opens PTY-backed terminal sessions inside the host surface. Files launches Yazi in a managed PTY when Yazi is installed. The application registry discovers installed Linux applications from XDG `.desktop` entries in user/system application directories, including Flatpak export directories. It records categories, keywords and icon metadata, supports category filtering and persistent favorites, and tracks child-process running/exit/failure status and keeps common forked GUI launchers alive in its process-group view after the initial launcher exits. Favorites are saved in the XDG config directory. The launcher refreshes on open and supports manual refresh; discovered apps are launched from parsed desktop-entry commands without invoking a shell. Steam can also be launched as an external GUI process through the same process-group supervisor as discovered applications; its native window remains managed by the system compositor and is not represented as a fake internal desktop window. When running under Niri, the workspace manager can list, focus, close, toggle fullscreen, and move native external windows between workspaces through Niri IPC. The desktop associates windows with launched apps by process group where possible, with StartupWMClass/desktop-ID/executable matching as a fallback; matching native windows also show the app as RUNNING in the Applications page. Browser and Settings are not yet implemented and are intentionally not shown as working launcher apps. Terminal selection, clipboard, mouse input, broader VT coverage, and real-machine testing remain incomplete.

See [the architecture notes](docs/ARCHITECTURE.md) for the implementation boundaries and staged plan.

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
