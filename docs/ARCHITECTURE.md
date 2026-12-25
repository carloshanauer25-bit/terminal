# Architecture

The terminal is being developed as a traditional terminal emulator first. It is not a desktop shell, window manager, browser, or application launcher.

## Planned boundaries

- **Window and input** — native window lifecycle, keyboard, mouse, focus, and resize events.
- **Renderer** — GPU cell and glyph rendering with a cached texture atlas, shader, and geometry for backgrounds, underlines, and cursor; independent from terminal semantics.
- **Terminal model** — visible screen, cursor and visibility state, cell attributes, primary/alternate buffers, and scrollback.
- **VT parser** — incremental parsing of control sequences and dispatch into the terminal model.
- **PTY/session** — launches the user's shell, transports bytes in both directions, and handles child-process lifecycle.
- **Platform layer** — Linux first, with platform-specific PTY and window details isolated behind interfaces.

## Milestones

1. Establish a small, testable screen model.
2. Add VT parsing and implement common control-sequence behavior.
3. Connect a PTY and launch the user's configured shell.
4. Add the native window and GPU text renderer.
5. Validate interactive shell use, resizing, input, and common terminal applications.
6. Add advanced compatibility such as Unicode grapheme widths, mouse reporting, clipboard support, and the Kitty graphics protocol.

## Current implementation

The screen model supports basic text placement, cursor movement and visibility, cell styles, single- and double-width Unicode cells, resizing, wrapping, erasing, scrolling, bounded scrollback, primary/alternate buffers, consistent resizing while the alternate buffer is active, and configurable scrolling regions. Combining marks and grapheme shaping remain incomplete.

The PTY/session layer uses `portable-pty` to launch a shell, forward input, stream output through a channel, report child exit, and propagate terminal resizes. A headless Terminal orchestration type now connects the PTY, incremental VT parser, and screen model. Its non-blocking process_output method drains available PTY bytes and applies them to the screen; callers can send input, resize, inspect the screen, and poll child exit.

The VT parser uses the `vte` crate for incremental escape-sequence parsing. It currently handles common cursor movement, line/display erasing, scrolling, save/restore cursor, basic SGR attributes, indexed colors, 24-bit RGB colors, DEC alternate-screen switching, cursor visibility modes, scrolling-region control, common mouse tracking modes, SGR mouse encoding, and DEC focus reporting.

This is an early compatibility layer, not a complete VT implementation. The native window uses winit and a wgpu-backed pixels surface. Glyphs are rasterized once into a bounded GPU texture atlas. Cell backgrounds, glyphs, underlines, and the cursor are drawn by a wgpu shader pipeline; the pixels crate still provides the native presentation surface. The event loop uses paced redraws rather than continuously busy-polling. The bundled oursh shell is launched when its sibling executable is available. Combining-mark/grapheme shaping, text selection, clipboard integration, mouse modifiers, and broad VT compatibility remain incomplete. Mouse-wheel scrollback navigation is implemented for the primary screen.
