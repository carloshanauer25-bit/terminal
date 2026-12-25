# Architecture

The terminal is being developed as a traditional terminal emulator first. It is not a desktop shell, window manager, browser, or application launcher.

## Planned boundaries

- **Window and input** — native window lifecycle, keyboard, mouse, focus, and resize events.
- **Renderer** — GPU-backed cell and glyph rendering, independent from terminal semantics.
- **Terminal model** — visible screen, cursor, cell attributes, alternate screen, and scrollback.
- **VT parser** — incremental parsing of control sequences and dispatch into the terminal model.
- **PTY/session** — launches the user's shell, transports bytes in both directions, and handles child-process lifecycle.
- **Platform layer** — Linux first, with platform-specific PTY and window details isolated behind interfaces.

## Milestones

1. Establish a small, testable screen model.
2. Add VT parsing and implement common control-sequence behavior.
3. Connect a PTY and launch the user's configured shell.
4. Add the native window and GPU text renderer.
5. Validate interactive shell use, resizing, input, and common terminal applications.
6. Add advanced compatibility such as Unicode grapheme widths, mouse reporting, alternate screen, and the Kitty graphics protocol.

## Current implementation

The screen model supports basic text placement, cursor movement, cell styles, resizing, wrapping, erasing, scrolling, and bounded scrollback.

The PTY/session layer uses `portable-pty` to launch a shell, forward input, stream output through a channel, report child exit, and propagate terminal resizes. A headless Terminal orchestration type now connects the PTY, incremental VT parser, and screen model. Its non-blocking process_output method drains available PTY bytes and applies them to the screen; callers can send input, resize, inspect the screen, and poll child exit.

The VT parser uses the `vte` crate for incremental escape-sequence parsing. It currently handles common cursor movement, line/display erasing, scrolling, save/restore cursor, basic SGR attributes, indexed colors, and 24-bit RGB colors.

This is an early compatibility layer, not a complete VT implementation. It can now launch and communicate with a shell through a PTY, but it does not yet open a window, implement alternate-screen mode, or provide full Unicode width handling.
