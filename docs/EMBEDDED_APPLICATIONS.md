# Embedded graphical application architecture

## Product requirement

A graphical application launched from Terminal Desktop must behave like an application *inside* Terminal Desktop:

- Its real native application process runs outside the terminal PTY.
- Its native window must not appear as a second, ordinary window on the host desktop.
- The application’s live rendered surface is presented inside Terminal Desktop's own workspace/window presentation.
- Pointer, keyboard, text, focus, resize, close, and lifecycle operations must reach the real application.
- The embedded view must remain live and interactive. A screenshot, remote thumbnail, or launcher status is not an implementation.

The terminal-native shell owns the surrounding experience: wallpaper, desktop widgets, launcher/dock, workspaces, panels, and rice/theme configuration. The GUI integration layer supplies interactive application surfaces to that shell. Terminal panes and TUI applications remain PTY-backed and are not converted into GUI surfaces.

## Runtime layers

```text
Terminal host / TUIOS-based terminal environment
└── Terminal Desktop shell
    ├── Wallpaper and desktop widgets
    ├── Launcher, dock, panels and workspaces
    ├── TUI app views -> managed PTY sessions
    └── Embedded GUI app views
        ├── Linux adapter -> native Wayland/XWayland surface capture + input
        └── macOS adapter -> native window capture/hosting + input
```

The host operating system should see the Terminal host/session, not a duplicate top-level window for every embedded application. Linux and macOS must implement this independently; Smithay/Wayland is not a macOS solution.

## Shared adapter contract

`src/desktop/embedded_apps.rs` defines the platform-neutral contract:

- `EmbeddedAppSpec`: app identity, executable, arguments, environment, initial size, and hidden-from-host requirement.
- `EmbeddedWindowInfo`: stable embedded window identity and current app/window metadata.
- `CapturedFrame`: owned pixel buffer, stride, format, and damage regions.
- `EmbeddedInput`: pointer, button, scroll, key, and text input.
- `EmbeddedAppBackend`: launch, event polling, frame capture, resize, input forwarding, focus, and close.

The contract is intentionally stricter than the existing app registry/compositor window-list API. Discovering or launching a native window is not equivalent to embedding it. A backend is complete only when it can provide live frames and route input to the same native window while suppressing its ordinary host-desktop presentation.

## Platform implementation requirements

### Linux

Use Terminal's own Wayland/XWayland integration to own client surfaces and their lifecycle. The compositor must expose a surface/frame handoff to the desktop renderer and route input back to the correct client surface. XWayland clients must follow the same embedded-window contract. Avoid depending on the host compositor to reparent or manage application windows.

### macOS

Use a native macOS implementation for app lifecycle, window identity, capture, focus, and input. Keep the shared app/window contract and shell behavior consistent with Linux, but do not introduce Smithay, Wayland, or XWayland into the macOS build. Any macOS API limitations must be documented and must not be papered over as equivalent functionality.

## Completion criteria

A real-app integration test must demonstrate all of the following for at least one GUI app on each first-class platform:

1. Launch from the Terminal Desktop launcher.
2. No duplicate ordinary host-desktop app window appears.
3. The live app content is rendered in the Terminal Desktop workspace.
4. Text input, keyboard shortcuts, pointer movement/clicks, and scrolling reach the app.
5. Resizing and focus changes work in both directions.
6. Close and unexpected process/window exit update the launcher and workspace state.
7. The app can be moved between Terminal Desktop workspaces without losing its surface.

Until these are demonstrated on both Linux and macOS, GUI embedding is incomplete.
