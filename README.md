# terminal

A native terminal emulator written in Rust, with a bundled shell called **oursh**.

The goal is a beautiful, fast everyday terminal with its own terminal model, rendering engine, and shell. Linux is the first target.

## Project status

**Early development — experimental.**

The project includes:
- A screen model, incremental VT parser, and PTY session layer.
- A native window using winit and a wgpu-backed pixels surface.
- Font rasterization and terminal-cell composition, currently performed on the CPU before the frame is uploaded to the GPU.
- **oursh**, an interactive Rust shell with a two-line prompt, current-directory and Git-branch context, command history, and starter built-ins.

The terminal launches a sibling `oursh` executable when available. Build both programs with:

```sh
cargo build --bins
cargo run --bin terminal
```

To try the shell on its own:

```sh
cargo run --bin oursh
```

oursh currently supports `cd`, `pwd`, `clear`, `export`, `help`, and `exit`, plus launching external programs. It is an early shell, not yet a drop-in replacement for Bash or Zsh; pipelines, redirection, expansion, scripting, and job control remain future work.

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

Keep the terminal model, parser, PTY, window/input layer, renderer, and shell separate. The next rendering step is moving glyph rendering into GPU resources rather than rasterizing every glyph on the CPU. Terminal compatibility work includes full Unicode width handling, alternate-screen mode, scrolling, clipboard, mouse input, and the Kitty graphics protocol.

## License

MIT. See [LICENSE](LICENSE).
