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

## Nested session launcher

The `terminal-session` binary is the first end-to-end session entry point for development. It starts the nested `terminal-compositor`, waits until the compositor control socket and private Wayland socket are ready, then launches `terminal-desktop` with its GUI toolkit backends directed to that private Wayland display. The desktop shell is therefore a Wayland client managed and rendered by Terminal's compositor, rather than a second top-level window on the host desktop. The desktop Settings entry launches the separate `terminal-settings` binary inside a managed terminal/PTY window. It is a keyboard-first ANSI TUI (arrow keys to navigate/change, Space to toggle widgets, S to save, Q to save and quit) and edits the same `settings.conf` file as the dashboard. The shell watches the file modification time and reloads dashboard preferences after the TUI saves, so changes apply without restarting the desktop. Build all binaries with `cargo build --features compositor --bins` (or `cargo build --bins` when the compositor feature is not needed); the `terminal-settings` executable must be beside `terminal-desktop` for the bundled launch path.

The shell currently uses an XDG toplevel identified by its stable app ID. Terminal configures it to the output size, pins it at the origin, assigns Smithay's background z-index so normal application windows always render above it (including after workspace remaps), and keeps it mapped across workspace switches. It is omitted from the ordinary application-window list and is never selected as the focused application when no app window is open. The shell's background dashboard currently contains terminal-style Workspace, Windows, and System widgets; native app surfaces are composed above the entire dashboard. This is a transitional desktop-role policy, not yet a dedicated layer-shell surface: panels, exclusive zones, and protocol-level layer placement are still future work.

Build and run the nested session from a graphical Linux session:

```sh
cargo build --features compositor --bins
./target/debug/terminal-session
```

Closing Terminal Desktop stops the nested compositor. This launcher intentionally does not change the user's login session, install a display manager entry, or start a DRM/KMS backend. It is a development integration step, not the standalone session implementation.

## Keyboard controls and automatic layouts

The nested compositor has a small set of global shortcuts (handled by Terminal itself):

| Shortcut | Action |
| --- | --- |
| **Super+Q** | Request close for the focused window |
| **Super+F** | Toggle fullscreen for the focused window |
| **Super+M** | Minimize the focused window |
| **Super+T** | Toggle automatic horizontal tiling for the current workspace |
| **Super+1…8** | Switch to workspace 1–8 |
| **Super+Alt+1…8** | Move the focused window to workspace 1–8 |
| **Super+L** | Lock the nested session with Swaylock |

Automatic horizontal tiling is opt-in and stored per workspace for the lifetime of the compositor. When enabled, visible, non-minimized, non-maximized, non-fullscreen windows are resized into equal-width columns. The compositor reflows that workspace when windows are mapped, removed, minimized/restored, moved between workspaces, or when the workspace is activated. Press Super+T again to return that workspace to floating placement; it stops automatic reflow but does not attempt to reconstruct pre-tiling geometry. The existing control API's `arrange` command also enables the requested layout as the workspace's automatic layout policy.

These shortcuts currently belong to the nested Winit development backend. Configurable bindings, keyboard-driven interactive move/resize, and persistence of layout policies across compositor restarts are not implemented yet.

## Session locking

The nested compositor now advertises Smithay's `ext-session-lock-v1` protocol. Pressing **Super+L** starts `swaylock`; its lock surface is rendered by Terminal's compositor above every application and workspace. Once a lock request arrives, the compositor clears application keyboard focus, routes pointer hit-testing only to the lock surface, and does not confirm the lock until a cleared/locked frame has been submitted. Unlocking through the session-lock protocol restores the topmost application focus.

Install `swaylock` in the host Linux environment before using the shortcut. Swaylock performs the account-password authentication through the system's PAM stack; Terminal does not collect or store passwords. The lock protocol server is part of the compositor, so this is more than an ordinary fullscreen window. The current shortcut is available in the nested Winit development backend. An optional idle timeout can be enabled with `TERMINAL_LOCK_TIMEOUT_SECS=600 ./target/debug/terminal-session` (replace `600` with the desired number of seconds); it resets on keyboard/pointer activity and after unlock. The default is disabled. Suspend-triggered locking, a native Terminal-designed lock client, and direct-backend input integration are not implemented yet. Until those are added and runtime-tested, treat this as an initial lock integration rather than a production security certification.

## Development safety

- Never replace the user's login session or host compositor during development.
- Never install, enable, or configure autostart for Terminal.
- First validate the nested backend as an ordinary app; standalone mode must be launched explicitly from a separate TTY/session.
- Do not call GUI integration complete until native Wayland apps and XWayland apps have been launched, focused, resized, moved between workspaces, and closed under Terminal's compositor.
- Do not use host-compositor IPC as a fallback for these behaviors.

## Current implementation status

The repository now contains an opt-in nested compositor binary, `terminal-compositor`, built on Smithay's Winit/GLES backend and its desktop `Space`/`Window` abstractions. It creates a private Wayland socket and output, accepts multiple Wayland clients and toplevels, cascades new windows into the space, tracks stacking order, removes destroyed toplevels, forwards keyboard and pointer events to the topmost window, composites all mapped surface trees, and sends frame callbacks. A private Unix control socket exposes a protocol-version-1 JSON request/response API. Wayland data-device focus follows keyboard focus, allowing native Wayland clients hosted by Terminal to exchange clipboard selections directly with one another. Terminal Desktop can launch apps, list windows and their title/app-id/workspace/focus/minimized/maximized/fullscreen metadata, focus and close windows, minimize/restore, move and resize them, toggle maximize/fullscreen, switch workspaces, and move windows between workspaces. Pointer motion uses Smithay's space hit-test to target the topmost mapped window; clicks raise and activate the selected window. Client-requested XDG move and resize operations are validated against the initiating client's active pointer grab and handled with Smithay pointer grabs; resize honors client min/max size hints and keeps the opposite edge anchored. Client XDG maximize, unmaximize, fullscreen, unfullscreen, and minimize requests are also routed through Terminal's window lifecycle. Smithay's `PopupManager` tracks XDG popup trees, handles initial configure and reposition requests, constrains popup geometry to the nested output, and provides popup pointer/keyboard grabs. Popup surfaces are included in rendering, frame callbacks, and pointer hit-testing. GUI apps are started as independent native processes with Terminal's `WAYLAND_DISPLAY`; when XWayland has reported ready, its `DISPLAY` is also passed to child processes and common toolkit backend lists permit Wayland-first with X11 fallback. The compositor now attempts to start Smithay's XWayland server, attaches its X11 window manager when available, maps associated X11 surfaces into the same compositor `Space`, renders those surfaces through the shared surface-tree renderer, and exposes their titles/classes, focus, and close requests through the existing window model. If the XWayland executable is unavailable or fails to start, the compositor remains usable for native Wayland apps and reports that X11 apps are disabled; it never falls back to the host `DISPLAY`.

Build both desktop binaries on Linux:

```sh
cargo build --features compositor --bins
```

Terminal Desktop starts the sibling `terminal-compositor` binary on the first GUI-app launch, then sends the selected app's executable and arguments over the private control socket. To run the nested compositor manually without launching an app, run `./target/debug/terminal-compositor`. The compositor uses `XDG_RUNTIME_DIR` for both sockets.

This is a working compositor bootstrap, not yet a complete desktop compositor. Current limitations include: the shell API is local development IPC and still needs protocol version negotiation, peer authentication beyond runtime-directory socket permissions, robust client reconnect/timeout handling, process-to-window association, and lifecycle synchronization tests. Window placement now supports manual horizontal tiling into equal-width columns and returning to a cascade from the Workspaces page; automatic layout, per-workspace saved policies, and a finished layout policy remain outstanding; server-side decorations, popup edge-case validation, richer pointer policy, and end-to-end runtime validation of interactive drag/resize remain outstanding. There are no server-side decorations, popup edge cases and drag-and-drop remain incomplete, X11 move, resize, maximize, and fullscreen requests now have initial window-lifecycle integration, and Terminal's shell IPC can control X11 window geometry and state. X11 resize constraints, interactive edge cases, and cross-protocol state synchronization still need hardening and runtime validation. Smithay's XWayland keyboard-grab protocol is registered and accepts grabs only for mapped Terminal-owned X11 surfaces, but games and other grab-heavy applications still require runtime validation. Clipboard selections are bridged between X11 and native Wayland clients in both directions for the standard clipboard selection; PRIMARY selection, host-OS clipboard integration, clipboard-manager persistence, and broader MIME-type interoperability remain outstanding. dmabuf/zero-copy is unvalidated, D-Bus-activatable app launch is unsupported, and there is no standalone DRM/KMS/libinput session. The command API and client-requested pointer grabs are implemented, but they still require real application/runtime validation and do not yet amount to a complete interactive window manager. GUI apps are not complete until these capabilities are implemented and runtime-tested.
