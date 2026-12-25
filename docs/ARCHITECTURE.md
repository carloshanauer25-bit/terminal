# Architecture

The terminal is being developed as a traditional terminal emulator first.
It is not a desktop shell, window manager, browser, or application launcher.

## Planned boundaries

- **Window and input** — native window lifecycle, keyboard, mouse, focus, and resize events.
- **Renderer** — GPU-backed cell and glyph rendering, independent from terminal semantics.
- **Terminal model** — visible screen, cursor, cell attributes, alternate screen, and scrollback.
- **VT parser** — established parser for control sequences; dispatches actions into the terminal model.
- **PTY/session** — launches the user's shell, transports bytes in both directions, and handles child-process lifecycle.
- **Platform layer** — Linux first, with platform-specific PTY and window details isolated behind interfaces.

## Milestones

1. Establish a small, testable screen model.
2. Add VT parsing and implement the core control-sequence behavior.
3. Connect a PTY and launch the user's configured shell.
4. Add the native window and GPU text renderer.
5. Validate interactive shell use, resizing, input, and common terminal applications.
6. Add advanced compatibility such as Unicode grapheme widths, mouse reporting, alternate screen, and the Kitty graphics protocol.

The order may evolve as integration exposes dependencies, but compatibility and a working terminal take priority over extra product features.

## Current implementation

The current code only contains the first screen-model milestone. It supports basic printable characters, line feed, carriage return, backspace, tab expansion, simple wrapping, cell styles, resizing, and bounded scrollback.

It does **not** yet parse ANSI/VT escape sequences, launch a shell, render a window, or provide complete Unicode width handling. Those are explicit next steps, not features to assume are already present.
