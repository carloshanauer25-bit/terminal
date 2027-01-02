# Platform and integration architecture

## Product identity

"Terminal Desktop" is a temporary repository/project label. The final product name, executable naming, bundle identifier, and Homebrew formula/cask names are intentionally undecided. The product will not be named TUIOS and must not present itself as an official TUIOS release.

## Product direction

We are building our own maintained TUIOS-based terminal environment and bundling it with the terminal emulator and shell already developed in this repository. GUIOS/GUIOS2 are not part of the product architecture.

See [TERMINAL_HOST_INTEGRATION.md](TERMINAL_HOST_INTEGRATION.md) for the runtime model and [RICE_GALLERY.md](RICE_GALLERY.md) for the preset appearance system. The current bundled collection contains 21 offline-ready looks, and `oursh` provides `rice list`, `rice apply <id>`, `rice current`, and `rice remove` commands. The in-app Gallery UI and real preview capture remain follow-up work.

## Platform support policy

Linux and macOS are first-class targets and must progress together. Windows is experimental.

A user-facing shared feature is complete only when it works on both Linux and macOS, or when a documented platform-specific implementation provides equivalent value within that OS's constraints.

## Shared engine and product layer

The maintained TUIOS derivative owns:
- terminal sessions and PTY lifecycle;
- terminal emulation and rendering inside TUIOS;
- panes, workspaces, layouts, session persistence;
- terminal-native interaction and keybindings.

Our product layer owns:
- product defaults and visual identity;
- settings model and configuration experience;
- themes, customization, and the Rice Gallery;
- dashboard and widgets;
- app launcher and GUI application integration;
- product-level lock-screen presentation and platform security handoff.

Our existing Rust terminal host owns the native terminal window, outer PTY, rendering surface, input events, and launches the bundled TUIOS client. The bundled `oursh` is the default shell for TUIOS panes through the inherited `SHELL` environment variable.

## Runtime topology

```text
Standalone application
└── Native terminal host (our Rust terminal emulator)
    └── Outer PTY
        └── Our TUIOS-based client
            └── TUIOS daemon / session manager
                ├── Pane PTY -> bundled oursh
                ├── Pane PTY -> bundled oursh
                └── Additional panes / workspaces

Kitty distribution
└── Kitty terminal
    └── Same TUIOS-based client and shared configuration
        └── TUIOS daemon / session manager
            └── Pane PTYs -> bundled oursh (or configured shell)
```

The outer terminal host is not a second desktop shell. It is the terminal surface in which our TUIOS client runs. TUIOS remains responsible for its own terminal panes and session lifecycle.

## Embedded graphical application integration

Graphical applications are ordinary native processes, but their live windows must be presented *inside Terminal Desktop*. They must not appear as duplicate ordinary windows on the host desktop. The desktop shell owns the surrounding wallpaper, widgets, launcher/dock, panels, workspaces, and rice configuration; the platform adapter supplies live, interactive application surfaces to that shell.

The shared contract is defined in `src/desktop/embedded_apps.rs`. It covers app launch, embedded window identity, captured frames, damage regions, resize, focus, close, and pointer/keyboard/text input forwarding. This is a contract and validation boundary, not a claim that either platform adapter is already complete.

### Linux platform adapter

Linux uses Terminal's Smithay/Wayland integration to own native Wayland and XWayland client surfaces. The implementation must hand live surface frames to the Terminal Desktop renderer and route input back to the corresponding client surface. The host compositor should see the Terminal session, not independent app windows. TUIOS continues to own terminal panes and PTY sessions.

### macOS platform adapter

macOS requires a native implementation for app lifecycle, window identity, capture/hosting, focus, and input. Smithay, Wayland, and XWayland are Linux-only and must not be used as the macOS implementation. Shared shell behavior and the embedded-app contract remain consistent across platforms; native APIs and any limitations are documented per platform.

A platform is not considered to have GUI embedding until a real application is launched without a duplicate host-desktop window, rendered live inside Terminal Desktop, and can be controlled, resized, focused, moved between workspaces, and closed from that embedded view.

## TUIOS source strategy

The compatibility baseline is upstream TUIOS commit `82999090e0b950f1cbe608835a666e4199b97cf6`, licensed under MIT.

Maintain our derivative as a clear, reviewable patch set against that baseline, then establish an owned fork/repository when the source-maintenance workflow is ready. Do not silently treat a temporary upstream checkout as our own fork. Prefer narrow changes and preserve all upstream and third-party notices. GUIOS and GUIOS2 are explicitly excluded.

## Distribution modes

- **Standalone:** bundle our terminal host, our TUIOS-based CLI, and our shell as sibling executables. The host automatically starts TUIOS when the bundled binary is present.
- **Kitty:** run the same TUIOS-based CLI inside Kitty, without launching our native terminal host.
- Shared settings and session behavior should remain consistent across both modes.

The current terminal host supports xterm-256color and true color. Kitty graphics protocol support is not yet complete; image-heavy TUIOS features must use text fallbacks until the host implements the required protocol behavior.

## Validation

CI builds and tests the TUIOS CLI and builds the terminal host plus shell on Ubuntu and macOS. This proves compile compatibility only. Interactive testing is still required for:
- startup and shutdown behavior;
- PTY output, input and resizing;
- keyboard and mouse reporting;
- shell selection and login behavior;
- terminal capability negotiation, clipboard, OSC and Kitty graphics;
- daemon persistence and reconnect behavior.

## Definition of done for platform parity

Every shared feature change identifies:
- shared engine/product behavior;
- Linux adapter work;
- macOS adapter work;
- tests/build coverage on both;
- any unavoidable OS-specific limitation and its equivalent behavior.
