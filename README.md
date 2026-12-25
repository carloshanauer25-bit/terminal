# terminal

A native terminal emulator written in Rust.

The goal is a traditional, everyday terminal emulator with its own terminal model and rendering engine. Linux is the first target. The project will prioritize shell and terminal-application compatibility before advanced graphics features.

## Project status

<em>Early development — not usable as a terminal emulator yet.</em>

The first commit establishes a renderer-independent screen model with basic text placement, cursor movement, cell styles, resizing, wrapping, and bounded scrollback. It does not yet open a window, launch a shell, or parse ANSI/VT escape sequences.

See [the architecture and milestone plan](docs/ARCHITECTURE.md).

## Development

Requirements:
- Rust stable (edition 2024)
- Cargo

Run the current core tests:

```sh
cargo fmt --all -- --check
cargo check --all-targets
cargo test --all-targets
```

A Codespaces/dev-container configuration and GitHub Actions CI workflow are included.

## Direction

The implementation is intentionally separated into a terminal model, VT parser, PTY/session layer, native window/input layer, and renderer. Advanced compatibility such as full Unicode width handling and the Kitty graphics protocol comes after the basic interactive terminal works.

## License

MIT. See [LICENSE](LICENSE).
