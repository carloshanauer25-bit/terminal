# Terminal host and TUIOS integration

The product name is intentionally undecided. "Terminal Desktop" is a repository placeholder, not the final brand.

## The actual application shape

We are building our own maintained TUIOS-based terminal environment. GUIOS is not part of this architecture: it is a separate graphical controller for TUIOS and does not provide the terminal-native product experience we want.

The standalone application is one bundled runtime:

1. **Our terminal emulator** (`terminal`) is the native app/window and renders the terminal screen.
2. **Our TUIOS-based engine** (`tuios`) runs inside that terminal's PTY and owns panes, workspaces, layouts, and terminal sessions.
3. **Our shell** (`oursh`) is the default shell launched inside TUIOS panes.

The terminal host looks for sibling executables named `tuios` and `oursh`. When `tuios` is present, it launches TUIOS automatically rather than opening a plain shell. It passes the bundled `oursh` path as `SHELL`, so TUIOS's shell resolver uses our shell for new panes when no explicit preferred shell overrides it. When the TUIOS binary is absent (development builds and standalone terminal use), the terminal keeps its existing behavior and opens `oursh` or the system shell.

This deliberately keeps the responsibilities separate:
- the host owns the native window, graphics surface, input events, and terminal rendering;
- TUIOS owns terminal sessions, PTYs, panes, workspaces, layouts, and TUI interaction;
- our shell owns the interactive command-line experience inside each pane.

TUIOS itself already manages terminal emulators inside its sessions. Our host terminal is the outer terminal surface that displays the TUIOS client. We are not trying to make GUIOS control the product.

## Two distribution modes, one engine

- **Standalone app:** package `terminal`, `tuios`, and `oursh` together. Launching the app starts TUIOS automatically.
- **Kitty mode:** users run our TUIOS-based CLI inside an existing Kitty terminal. This reuses the same session engine and product configuration without starting our native terminal host.

The standalone host currently advertises `xterm-256color` and true color. Kitty graphics protocol support in our terminal emulator is not yet complete; image-heavy TUIOS features must gracefully use text fallbacks until the host implements the required graphics protocol. We must not claim full Kitty-protocol compatibility prematurely.

## TUIOS source ownership

Our implementation is a maintained derivative of upstream TUIOS, not an official TUIOS distribution. The current compatibility baseline is:

- Upstream: https://github.com/Gaurav-Gosain/tuios
- Commit: `82999090e0b950f1cbe608835a666e4199b97cf6`
- License: MIT

We should keep our changes as a reviewable patch set against this pinned baseline, then move to an owned fork/repository when the source-maintenance workflow is established. Do not treat a temporary CI checkout of upstream as proof that we already own a fork. Do not import GUIOS or GUIOS2.

## Platform policy

Linux and macOS are first-class:
- Linux builds the same terminal host, TUIOS engine, and shell, with the Linux compositor/window integration.
- macOS builds the same shared engine and shell with the native macOS host/window integration.
- Windows is experimental and outside the parity commitment for now.

The TUIOS CLI and the standalone terminal bundle must build on Linux and macOS in CI. Runtime behavior still requires interactive testing on both platforms; a successful build alone is not a runtime compatibility guarantee.

## Existing GUI integration

The existing Smithay compositor and window-management work remains the Linux GUI integration prototype. It is not replaced by GUIOS. The long-term desktop host can present native GUI applications alongside the terminal-native TUIOS environment:
- Linux: Smithay/Wayland/XWayland.
- macOS: native macOS windows and app lifecycle.

The terminal host + TUIOS bundle is the first vertical slice. Native GUI application integration remains a separate layer.

## Next integration milestones

1. Build and package the three sibling executables on Linux and macOS.
2. Verify that TUIOS launches inside our terminal host and that its nested PTY output, keyboard input, resize, focus, and mouse reporting behave correctly.
3. Verify that new TUIOS panes launch `oursh` through the inherited `SHELL` path.
4. Audit and implement missing terminal protocol support, especially Kitty graphics, clipboard, keyboard extensions, and OSC behavior.
5. Move the pinned upstream baseline into an owned fork/patch workflow and apply our product defaults and interface changes there.
6. Bring the same shared session behavior to Kitty mode.
