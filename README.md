# terminal

A native terminal emulator written in Rust, with a bundled shell called **oursh**.

The goal is a beautiful, fast everyday terminal with its own terminal model, rendering engine, and shell. Linux is the first target.

## Project status

**Early development — experimental.**

The project includes:
- A screen model, incremental VT parser, and PTY session layer.
- A native winit window with a wgpu-backed surface and paced redraw loop.
- A GPU cell renderer: backgrounds, glyphs, underlines, and the cursor are drawn with wgpu geometry and a shader. Glyphs are rasterized once into a cached texture atlas.
- **oursh**, an interactive Rust shell with a two-line prompt, current-directory and Git-branch context, persistent history, command/path completion, history suggestions, and starter built-ins.

The terminal launches a sibling `oursh` executable when available. Build both programs with:

```sh
cargo build --bins
cargo run --bin terminal
```

To try the shell on its own:

```sh
cargo run --bin oursh
```

oursh currently supports `cd`, `pwd`, `clear`, `export`, `help`, and `exit`, plus launching external programs. Tab completes built-in commands, executables found on `PATH`, and file paths; previous commands can be suggested from history. Basic external-command pipelines (`|`), input/output redirection (`<`, `>`, `>>`, `2>`), command sequencing (`;`), and common DEC mouse tracking modes with SGR mouse reports are supported. Mouse modifiers and mouse-wheel scrollback navigation are not implemented yet. Built-ins still run standalone and cannot yet be pipeline stages or redirection targets. It is an early shell, not yet a drop-in replacement for Bash or Zsh; basic `$NAME`/`${NAME}` and `~` expansion are supported without shell-style word splitting. Command substitution, scripting, and job control remain future work.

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

Keep the terminal model, parser, PTY, window/input layer, renderer, and shell separate. The renderer now draws cell backgrounds, glyphs, underlines, and the cursor through wgpu. Further rendering work can focus on efficient dirty-cell updates, shaping, and reducing the remaining presentation-buffer overhead. Terminal compatibility work still includes grapheme-cluster and combining-mark shaping, clipboard integration, focus reporting, and the Kitty graphics protocol.

## License

MIT. See [LICENSE](LICENSE).
