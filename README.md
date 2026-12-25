# terminal

A native terminal emulator written in Rust.

The goal is a traditional, everyday terminal emulator with its own terminal model and rendering engine. Linux is the first target. The project prioritizes shell and terminal-application compatibility before advanced graphics features.

## Project status

**Early development — not yet usable as a daily terminal.**

The repository currently contains a renderer-independent screen model, bounded scrollback, basic cell styling, an incremental VT parser for common cursor, erase, scroll, and SGR sequences, and a PTY session layer plus a headless Terminal type that connects shell output to the parser and screen model. GitHub Actions CI and a Rust Codespaces dev-container configuration are included.

See [the architecture and milestone plan](docs/ARCHITECTURE.md).

## Development

Requirements:
- Rust stable (edition 2024)
- Cargo

Run the checks:

```sh
cargo fmt --all -- --check
cargo check --all-targets
cargo test --all-targets
```

## Direction

The implementation is separated into a terminal model, VT parser, PTY/session layer, native window/input layer, and renderer. Advanced compatibility such as full Unicode width handling and the Kitty graphics protocol comes after a basic interactive terminal works.

## License

MIT. See [LICENSE](LICENSE).
