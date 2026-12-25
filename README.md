# terminal

A native terminal emulator written in Rust, with a bundled shell called **oursh**.

The goal is a beautiful, fast everyday terminal with its own terminal model, rendering engine, and shell. Linux is the first target.

## Project status

**Early development — experimental.**

The project includes:
- A screen model, incremental VT parser, and PTY session layer.
- A native winit window with a wgpu-backed surface and paced redraw loop.
- A GPU cell renderer: backgrounds, glyphs, underlines, and the cursor are drawn with wgpu geometry and a shader. Glyphs are rasterized once into a cached texture atlas.
- **oursh**, an interactive Rust shell with a two-line prompt, current-directory and Git-branch context, persistent history, command/path completion, history suggestions, safe common-typo correction, and starter built-ins.

The terminal launches a sibling `oursh` executable when available. Build both programs with:

```sh
cargo build --bins
cargo run --bin terminal
```

To try the shell on its own:

```sh
cargo run --bin oursh
```

oursh currently supports `cd`, `pwd`, `clear`, `export`, `help`, and `exit`, plus launching external programs. Tab completes built-in commands, executables found on `PATH`, and file paths; previous commands can be suggested from history. A small allowlist automatically fixes unambiguous common typos such as `sl` → `ls`, `gti` → `git`, and `claer` → `clear`. Other unknown commands are never silently rewritten: oursh offers a close match when one is available. Basic external-command pipelines (`|`), input/output redirection (`<`, `>`, `>>`, `2>`), command sequencing (`;`), and common DEC mouse tracking modes with SGR mouse reports, DEC focus reporting, and mouse-wheel scrollback navigation are supported. Mouse-wheel scrolling navigates primary-screen scrollback when an application has not enabled mouse tracking; mouse modifiers and text selection are still pending. Built-ins still run standalone and cannot yet be pipeline stages or redirection targets. It is an early shell, not yet a drop-in replacement for Bash or Zsh; basic `$NAME`/`${NAME}` and `~` expansion are supported without shell-style word splitting. Command substitution, scripting, and job control remain future work.

### Reusing an established terminal core

A small adapter for [Rio-VT](https://github.com/raphamorim/rio/tree/v0.5.32/rio-vt) is included and covered by smoke tests. Rio-VT provides a mature VT state machine, grid, scrollback, selection, search, and graphics-protocol handling without imposing its renderer. The adapter is currently an evaluation/migration path; the app still uses the original screen/parser until the Rio-VT renderer bridge is complete and verified. See [third-party notices](THIRD_PARTY_NOTICES.md).

## Development

Requirements:
- Rust stable (edition 2024)
- A graphics environment supported by wgpu
- A system monospace font (DejaVu Sans Mono or Liberation Mono on Linux)

Run checks:

```sh
cargo fmt --all -- --check
cargo check --all-targets
cargo test --all-targets
```

## Direction

Keep the terminal model, parser, PTY, window/input layer, renderer, and shell separate. The current `terminal` binary is a standalone development frontend: it owns a winit window and starts oursh as the child process inside its PTY. That is not the final software-side arrangement. The future software host will own the window and create a terminal view only when the user opens a terminal pane; oursh will remain an invisible child process inside that view's PTY, never a separate GUI window. The renderer now draws cell backgrounds, glyphs, underlines, and the cursor through wgpu. Further rendering work can focus on efficient dirty-cell updates, shaping, and reducing the remaining presentation-buffer overhead. Terminal compatibility work still includes grapheme-cluster and combining-mark shaping, clipboard integration, text selection, mouse modifiers, and the Kitty graphics protocol.

## License

MIT. See [LICENSE](LICENSE).
