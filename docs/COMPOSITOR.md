# Terminal Compositor

## Non-negotiable direction

Terminal implements and owns its own Wayland compositor from the first implementation phase. It does not depend on Niri, Mutter, KWin, or another host window manager to manage Terminal's application windows. The existing desktop is only a safe place to run development builds; it is not the owner of Terminal's internal windows.

The same compositor core must run in two output modes:

- **Nested development mode:** Terminal's compositor runs as a Wayland client inside the existing session. Its own Wayland socket is exported to child applications, and it composites those client surfaces into its own output window. The host compositor sees one Terminal window; it does not manage the individual apps.
- **Standalone session mode:** the same compositor core uses a direct DRM/KMS backend and owns the display/input session. No window policy or application lifecycle code is rewritten for this mode.

Nested mode is not a throwaway prototype or a second window manager. It is an output/input backend for the same compositor state machine. The product's application model, surface lifecycle, focus, workspaces, and shell control API are shared.

## Responsibilities

### Compositor core
- Own the Wayland display and client connections.
- Track surface trees, xdg-shell roles, popups, configure/ack state, and destruction.
- Track app identity, PID, startup metadata, and surface-to-application association.
- Own focus, keyboard and pointer routing, activation, stacking, window geometry, workspaces, and layout.
- Support resize, minimize, maximize, fullscreen, close, and workspace movement.
- Import client buffers and schedule frames through the renderer/output abstraction.
- Expose a versioned local control API to Terminal's shell.

### GUI process runtime
- Launch applications as ordinary native processes, never in a PTY.
- Set WAYLAND_DISPLAY to Terminal's socket and set XDG_RUNTIME_DIR correctly.
- Launch X11 apps through Terminal's XWayland instance and pass its DISPLAY.
- Keep process supervision separate from Wayland surface lifetime; one process can own multiple windows and launchers can exit after handing off to a daemon.

### TUI runtime
- Continue to run terminal applications such as Yazi in managed PTY sessions.
- TUI windows are terminal-engine views, not Wayland client surfaces.
- The terminal emulator and its PTY are not used to render GUI applications.

## Implementation layers

1. Wayland server and protocol state.
2. Compositor-owned surface/toplevel model.
3. Input seat and focus routing.
4. Renderer and output abstraction.
5. Nested backend for safe development.
6. Direct DRM/KMS + libinput/libseat backend for standalone sessions.
7. XWayland process and X11 window-manager bridge.
8. Shell IPC and application lifecycle integration.

Keep these layers separate so the output backend can change without changing window policy or app behavior.

## Rust implementation strategy

Use Smithay as the initial protocol/backend building-block candidate. Smithay is not a complete compositor or window manager: it supplies low-level Wayland protocol, backend, input, output, and optional XWayland helpers. Terminal still owns its window policy, layout, renderer decisions, shell IPC, and user experience. Pin a released Smithay version and enable only the required features; avoid copying a full compositor wholesale or importing unrelated desktop behavior.

Reference: https://github.com/Smithay/smithay
Documentation: https://docs.rs/smithay/

## Development safety

- Never replace the user's login session or host compositor during development.
- Never install, enable, or configure autostart for Terminal.
- First validate the nested backend as an ordinary app; standalone mode must be launched explicitly from a separate TTY/session.
- Do not call GUI integration complete until native Wayland apps and XWayland apps have been launched, focused, resized, moved between workspaces, and closed under Terminal's compositor.
- Do not use host-compositor IPC as a fallback for these behaviors.

## Current implementation status

The repository now contains an initial opt-in nested compositor binary, `terminal-compositor`, built on Smithay's Winit/GLES backend. It creates a private Wayland socket, advertises an output, accepts Wayland clients, configures basic xdg-shell toplevels, forwards host keyboard input to the focused first toplevel, composites client surface trees, and sends frame callbacks. It can launch one child application with the compositor's `WAYLAND_DISPLAY`.

Build and launch on a Linux development session:

```sh
cargo run --features compositor --bin terminal-compositor -- foot
```

Replace `foot` with an installed Wayland application. The compositor uses `XDG_RUNTIME_DIR` to create its socket. This is an early protocol/rendering proof, not yet a complete desktop compositor.

Not implemented in this bootstrap yet: pointer event forwarding and click-to-focus, window placement/stacking policy, decorations, popups, clipboard correctness, dmabuf import/zero-copy validation, XWayland, app registry integration, shell IPC, multi-window lifecycle controls, and standalone DRM/KMS/libinput session. Do not describe graphical-app support as complete until those capabilities are implemented and runtime-tested.
