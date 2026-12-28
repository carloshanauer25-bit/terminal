# Terminal Desktop: platform and integration architecture

## Product direction

Terminal Desktop uses TUIOS as its terminal-session and TUI window-management foundation instead of reimplementing terminal multiplexing, PTY ownership, terminal emulation, layouts, session persistence, and the terminal UI.

Terminal Desktop remains its own product: it owns the desktop experience, defaults, dashboard/widgets, settings experience, keybinding profile, lock-screen presentation, application integration, and platform adapters.

Upstream: https://github.com/Gaurav-Gosain/tuios

TUIOS is MIT-licensed. Preserve upstream copyright and license notices for all reused or modified code, and maintain a clear record of upstream version/commit and local patches.

## Platform support policy

Linux and macOS are first-class targets. Windows is experimental and is not part of the parity commitment yet.

A user-facing feature is considered complete only when:
- it works on Linux and macOS, or
- it has an explicitly documented platform-specific implementation that delivers equivalent user value.

Do not silently ship a Linux-only feature as universally available. CI must build and test both Linux and macOS for shared code and platform adapters.

### Shared across Linux and macOS

The following should use the same TUIOS-backed implementation and product-level behavior wherever possible:
- terminal sessions, panes, workspaces, layouts and persistence;
- terminal rendering and keyboard/mouse interaction;
- Terminal Desktop keybinding defaults and remapping;
- settings model, configuration format, themes and customization;
- dashboard/widget definitions, ordering, visibility and preferences;
- command palette, launcher model and app metadata;
- lock-state model, timeout policy and lock-screen UI where supported by the host security model.

Shared configuration must be portable between Linux and macOS. Platform-specific settings belong in clearly named platform sections and must not invalidate the shared configuration.

### Linux platform adapter

Linux uses Smithay for the Wayland compositor and native desktop integration. This adapter owns:
- Wayland and XWayland clients;
- compositor window lifecycle, stacking, focus and workspace integration;
- layer-shell/background placement for the dashboard and widgets;
- session-lock protocol integration and Linux authentication handoff;
- Linux application discovery and launching.

TUIOS remains the terminal/session engine. It is integrated with the compositor through a defined bridge rather than embedding Smithay into TUIOS.

### macOS platform adapter

macOS does not use Smithay or Wayland. It uses a native macOS host/window integration layer while sharing the TUIOS session engine and Terminal Desktop product behavior.

The macOS adapter owns:
- native app/window lifecycle and focus integration;
- native application discovery and launching;
- macOS secure lock/authentication integration, respecting system security APIs;
- native window presentation for GUI apps.

The same dashboard, settings, themes, keybinding profile, terminal sessions and widgets should be available. Where macOS window-management APIs differ from Linux, expose equivalent actions where the OS permits them and document unavoidable differences.

## Integration architecture

Keep the boundary explicit:

1. **TUIOS core** — upstream terminal sessions, PTYs, terminal emulation, panes, workspaces and terminal rendering.
2. **Terminal Desktop product layer** — shared defaults, settings schema, keybinding profile, widgets, dashboard model, launcher model and product-specific UI.
3. **Platform adapters** — Linux/Smithay and macOS/native window integration.
4. **Bridge** — a narrow, versioned interface for session/window metadata, lifecycle commands, focus, geometry and events. Prefer TUIOS's supported daemon/client protocols over private in-process coupling.

Do not fork large parts of TUIOS without a concrete requirement. Prefer upstream APIs/configuration and small, reviewable patches. Keep local changes isolated so upstream updates remain practical.

## Migration plan

### Phase 0 — architecture and compatibility spike
- Pin an upstream TUIOS release/commit and record its license/notice.
- Build TUIOS on Linux and macOS in CI.
- Verify the supported daemon/client protocol and the GUI bridge.
- Prototype one TUIOS session inside the Terminal Desktop Linux compositor and launch one ordinary GUI application above it.
- Prototype the same TUIOS session and Terminal Desktop controls on macOS using the native host adapter.
- Do not replace the existing implementation until both platform paths have a credible integration route.

### Phase 1 — shared TUIOS foundation
- Add TUIOS as a pinned dependency/submodule/vendor integration, choosing the least invasive maintainable option after the spike.
- Make Terminal Desktop's launch/session lifecycle use TUIOS.
- Preserve a small compatibility layer for existing app launch and compositor control.
- Add Linux and macOS CI jobs.

### Phase 2 — shared product experience
- Move settings and keybinding defaults to a shared, portable configuration model.
- Implement the Terminal Desktop dashboard/widgets as a shared product layer.
- Add product themes, customization and launcher behavior.
- Keep widgets behind application windows on Linux; use the equivalent background surface on macOS.

### Phase 3 — platform-native integration
- Linux: harden Smithay, XWayland, layer-shell, GUI app compatibility, session lock and input/clipboard behavior.
- macOS: implement native window integration, application lifecycle and secure lock behavior.
- Track parity explicitly; Windows remains experimental until separately prioritized.

## Definition of done for parity

Every feature PR must identify:
- shared behavior and shared implementation;
- Linux-specific adapter work;
- macOS-specific adapter work;
- tests/build coverage on both platforms;
- any justified platform limitation and the equivalent behavior provided.

A feature must not be marked complete while one first-class platform is silently missing it.
