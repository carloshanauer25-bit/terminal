# Architecture

The project has two cooperating parts: a reusable terminal engine and a desktop host application. Terminal Desktop is initially an ordinary application window launched from the user's existing desktop environment. It must not modify login sessions, replace Niri, install or start a compositor, or enable autostart during this prototype phase.

## Major boundaries

- **Terminal engine** — terminal model, VT parser, PTY/session, input translation, and terminal rendering. It should be mountable by another host and instantiated only when the user opens a terminal view.
- **Desktop host** — owns the main native window, event loop, GPU/UI context, application lifecycle, and desktop-level state.
- **Desktop shell** — panels, app launcher, dock, workspace switcher, status area, and visual theme.
- **Internal window manager** — tracks app windows, focus, stacking, minimize/restore, close, geometry, and workspace assignment inside the host surface. These are not native OS windows.
- **Application rendering** — a bridge for embedding application content and forwarding input. The first proof should embed one graphical app without creating an independent OS window.
- **Platform integration** — Linux-first capabilities that can be added after the application-host prototype is reliable.

## Current implementation

The terminal engine is exposed from the library crate. The standalone `terminal` binary remains a development frontend that owns a winit window and launches `oursh` as the child process inside its PTY.

The new `terminal-desktop` binary uses egui/eframe to open a separate native host window. The shell is moving toward a terminal-native desktop: an intentionally empty workspace by default, a compact text-first workspace header, box-drawing separators, and a keyboard-driven application launcher (Ctrl+Space). Applications open as internal windows over the empty canvas. The previous navigation rail, pinned-app dashboard, and bottom dock are no longer part of the default workspace. Egui owns in-host window movement and resizing. Ctrl+Alt+Left/Right switches workspaces. Optional widgets are a later layer and must remain behind application windows, configurable, and absent by default.

The internal window model is separate from the native Niri window manager. Niri continues to manage the one Terminal Desktop host window like any other application.

## Integration sequence

1. Keep Terminal Desktop launchable as a regular application on Niri.
2. **First terminal integration implemented:** opening a Terminal app window creates a PTY-backed terminal view inside the host surface and launches bundled `oursh` when available. It forwards text and common special keys, resizes the PTY, and renders the terminal screen through egui. It still needs selection, clipboard, mouse input, broader VT coverage, and real-machine testing.
3. Prove one graphical application can be rendered inside the desktop surface with responsive input and no unwanted separate OS window. Select a suitable embedding/runtime technology based on the first target application rather than assuming the terminal graphics protocol can embed arbitrary native apps.
4. Grow the internal window manager: tiling/floating modes, persistent geometry, richer focus/stacking behavior, keyboard shortcuts, and workspace polish.
5. Establish the TUI visual system: configurable palettes, monospaced typography, box-drawing borders, optional panels/widgets, and keyboard-first navigation. Keep the workspace empty by default and ensure application windows stack above any optional widgets.
6. Replace the Files, Browser, and Settings shells with real application integrations and customization.
7. Only after repeated real-machine validation should deeper compositor/session integration be considered.

## Terminal engine details

The screen model supports basic text placement, cursor movement and visibility, cell styles, single- and double-width Unicode cells, resizing, wrapping, erasing, scrolling, bounded scrollback, primary/alternate buffers, consistent resizing while the alternate buffer is active, and configurable scrolling regions. Combining marks and grapheme shaping remain incomplete.

The PTY/session layer uses `portable-pty` to launch a shell, forward input, stream output through a channel, report child exit, and propagate terminal resizes. A headless Terminal orchestration type connects the PTY, incremental VT parser, and screen model. Its non-blocking `process_output` method drains available PTY bytes and applies them to the screen.

The VT parser uses `vte` for incremental escape-sequence parsing. It handles common cursor movement, line/display erasing, scrolling, save/restore cursor, basic SGR attributes, indexed colors, 24-bit RGB colors, DEC alternate-screen switching, cursor visibility modes, scrolling-region control, common mouse tracking modes, SGR mouse encoding, and DEC focus reporting. This is an early compatibility layer, not a complete VT implementation.

## Rendering technology

The standalone terminal frontend uses winit and a wgpu-backed pixels surface. Its renderer draws cell backgrounds, glyphs, underlines, and the cursor through a wgpu shader and cached glyph texture atlas.

Terminal Desktop currently uses egui/eframe for its native application shell and internal window UI. This is a deliberate starting framework, not a final commitment to the rendering bridge for every future application. The terminal renderer currently uses a different wgpu generation from eframe's renderer, so direct GPU-resource sharing is not implemented. The terminal-view extraction milestone must resolve this boundary explicitly rather than pretending the existing standalone renderer is already embeddable.

## Compatibility and limitations

The terminal is an early compatibility layer. Combining-mark/grapheme shaping, text selection, clipboard integration, mouse modifiers, and broad VT compatibility remain incomplete. Rio-VT is included as an evaluation/migration path; it is not yet the active production parser/screen engine.
