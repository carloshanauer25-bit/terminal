# Architecture

Terminal Desktop is a terminal-native application environment. It is not a conventional desktop environment recreated inside a terminal-looking window. The product should make terminal workflows easier to discover, customize, and combine, while providing compatibility for GUI software and games.

During early development, Terminal Desktop remains an ordinary application launched from the user's existing desktop. It must not modify login sessions, replace the host compositor, install or start a compositor, or enable autostart.

## Product boundaries

- **Terminal engine** — reusable terminal model, VT parser, PTY/session management, input translation, and rendering. It must be mountable by the desktop host.
- **Desktop host** — owns the native host window, event loop, rendering context, application lifecycle, and desktop-level state.
- **Terminal-native shell** — dashboard, launcher, workspaces, panels, layout, keyboard navigation, theme, and customization. Its visual language is terminal-first: monospace typography, text, box-drawing borders, restrained colors, and keyboard-first interaction.
- **Application runtime** — starts and manages applications according to their capabilities. It should not hardcode each application's implementation into the window manager.
- **TUI application integration** — launches existing terminal applications in managed PTY sessions. Yazi is the intended file-manager integration example; Settings and core environment tools should be purpose-built TUIs where appropriate.
- **Native application modules** — first-party tools such as the launcher, settings, workspace manager, and agent interface. These should use a common app lifecycle and command/action interface.
- **GUI compatibility layer** — launches and supervises external graphical apps and games (for example Steam). Window embedding/management is platform-specific and must be implemented using real Linux display-system capabilities, not simulated by drawing a fake window in the host UI.
- **Agent runtime** — exposes approved tools and contextual actions to agents, with explicit permission boundaries, visible execution, cancellation, and logs.

## Current implementation

The terminal engine is exposed from the library crate. The standalone `terminal` binary remains a development frontend that owns a winit window and launches `oursh` as the child process inside its PTY.

The `terminal-desktop` binary uses egui/eframe as an experimental native host. It has a compact text-first workspace header, box-drawing separators, a keyboard-driven application launcher (Ctrl+Space), workspace switching, an internal window model, and a PTY-backed terminal view. The host framework is provisional; it must not dictate a conventional desktop UX or prevent a terminal-native application model.

The desktop has PTY-backed launch paths for Terminal and Files (Yazi). The UI talks to a compositor-neutral window-management facade; its optional Niri implementation is a development adapter only. Replacing that adapter with Terminal's own lightweight window manager must not require changes to the app registry or desktop UI. The application registry discovers visible `.desktop` entries from XDG user/system data directories and Flatpak exports, parses command arguments and common field codes, launches ordinary entries directly without a shell, and uses the freedesktop `org.freedesktop.Application.Activate` method for valid entries marked `DBusActivatable=true`. D-Bus activation is reported as LAUNCHED until a native window is observed; the short-lived `gdbus` client is not mistaken for the app process. Registry metadata includes stable desktop-entry IDs, categories, keywords, icon names, persistent favorites, and per-app process status. Favorites are stored under the user's XDG config directory. The launcher rescans when opened and offers manual refresh; the Applications page supports category filtering, search and favorite management. On Unix, direct GUI launches are placed in their own process groups so common fork-and-exit launchers can remain tracked. A matching native window can also associate by process group, StartupWMClass, desktop ID, or executable basename. Installed Steam games are discovered from Steam library `appmanifest_*.acf` files and launched via the detected Steam desktop entry with `-applaunch`; their expected `steam_app_<appid>` window identity is registered for association. Native GUI windows remain host-compositor-owned during this development stage; they are not falsely drawn as embedded egui windows. Browser and a native Settings TUI remain future work. The old dashboard/page implementation is not the product specification and should be replaced by the terminal-native application experience as it develops.

## Application model

Applications should be described independently of the window manager. A registry/manifest should provide, at minimum:

- Stable application ID and display name.
- Category, keywords, icon metadata, and discoverability/favorite metadata.
- Launch kind: embedded TUI, first-party native TUI, or external GUI.
- Executable/arguments or an internal module factory, as appropriate.
- PTY and terminal requirements for TUI applications.
- Lifecycle state, process identity, working directory, environment, and exit status.
- Capabilities and permissions required by the application.

The window/workspace manager should handle placement, focus, stacking, and lifecycle without knowing application-specific behavior.

### TUI applications

A TUI application runs as a child process in a managed PTY. The desktop provides terminal dimensions, input, output, resize, exit handling, and session restoration where supported. Existing tools should be reused rather than reimplemented. Yazi is the first target for the file-manager experience.

### GUI applications and games

GUI compatibility is an important adoption feature, but it is not the default application model. The registry now supports ordinary XDG desktop-entry launching, freedesktop D-Bus activation, and Steam library game discovery/`-applaunch`. Directly launched processes are supervised by process group, while D-Bus-activated applications and Steam games launched through an already-running Steam daemon require native-window identity to establish their actual running state. The optional host adapter currently supplies that information only when the development environment exposes it. Standalone AppImages in common locations (`~/Applications`, `~/Apps`, `~/.local/bin`, `~/.local/share/appimages`, and `/opt`) are discovered directly when executable. Entries marked `Terminal=true` are now routed into managed PTY sessions, and their launcher status reflects when the app is open in a Terminal Desktop terminal window. Deeper window integration must be implemented against real Wayland/X11 capabilities, behind the compositor-neutral facade. The current Niri implementation is temporary development scaffolding only; no application-runtime feature may require it. A minimal Terminal-owned window manager/compositor is a later product milestone. Wayland's application isolation means arbitrary native windows cannot simply be reparented into an egui surface; true embedding requires a compositor architecture that owns those surfaces. Until then, native external windows are managed honestly rather than represented as fake embedded views.

### Agents

Agents should be exposed as a first-class terminal-native application. The initial integration should focus on a clear interface for tasks, tool permissions, execution output, cancellation, and audit history. Agents must not receive unrestricted shell/file/system access by default. Tool access should be explicit, scoped, and user-approved.

## Integration sequence

1. **Stabilize the terminal host.** Keep the standalone terminal and desktop terminal view sharing one engine; improve input, selection, clipboard, mouse reporting, and resize behavior.
2. **Establish the application runtime.** The registry provides stable discovered-app descriptors, categories, keywords, persistent favorites, process supervision, exit/failure status, freedesktop D-Bus activation, and Steam game discovery. Next, route `Terminal=true` applications into managed PTY sessions and make native-window identity/lifecycle reliable across host backends.
3. **Deliver real TUI applications.** Integrate Yazi through a managed PTY, then build Settings and environment controls as native TUIs. Remove placeholder app screens that imply integrations are complete.
4. **Make the experience discoverable.** Build a searchable launcher, onboarding/help, command palette, keyboard shortcut reference, and customization UI with sensible defaults.
5. **Add agent integration.** Start with a permission-aware agent TUI and a narrow tool API; add more capabilities only with clear approvals and logs.
6. **Deliver GUI compatibility.** External GUI/game discovery, direct launch, D-Bus activation, Steam library game launch, and a replaceable window-backend facade are implemented in the current prototype. Complete native-window lifecycle and focus/workspace integration for the supported development backend, then replace it with Terminal's own lightweight window-management layer. Universal embedding is not a goal unless the product owns the compositor surfaces.
7. **Expand customization.** Themes, palettes, fonts, borders, layouts, optional widgets/panels, per-workspace configuration, and app behavior should be user-configurable. Keep the default workspace uncluttered.
8. **Validate on real Linux systems.** Continue running as a normal app on the host desktop while the product is developed. Treat any host-compositor adapter as temporary; do not make Niri a runtime or architectural requirement. Build the Terminal-owned lightweight window-management layer only after the terminal-native desktop and application runtime are usable.

## Terminal engine details

The screen model supports basic text placement, cursor movement and visibility, cell styles, single- and double-width Unicode cells, resizing, wrapping, erasing, scrolling, bounded scrollback, primary/alternate buffers, consistent resizing while the alternate buffer is active, and configurable scrolling regions. Combining marks and grapheme shaping remain incomplete.

The PTY/session layer uses `portable-pty` to launch a shell, forward input, stream output through a channel, report child exit, and propagate terminal resizes. A headless Terminal orchestration type connects the PTY, incremental VT parser, and screen model. Its non-blocking `process_output` method drains available PTY bytes and applies them to the screen.

The VT parser uses `vte` for incremental escape-sequence parsing. It handles common cursor movement, line/display erasing, scrolling, save/restore cursor, basic SGR attributes, indexed colors, 24-bit RGB colors, DEC alternate-screen switching, cursor visibility modes, scrolling-region control, common mouse tracking modes, SGR mouse encoding, and DEC focus reporting. This is an early compatibility layer, not a complete VT implementation.

## Rendering technology

The standalone terminal frontend uses winit and a wgpu-backed pixels surface. Terminal Desktop currently uses egui/eframe for its host UI and internal window UI. This is an experimental implementation choice, not a commitment to use GUI widgets as the product's primary interaction model.

The terminal renderer currently uses a different wgpu generation from eframe's renderer, so direct GPU-resource sharing is not implemented. Any future renderer consolidation or terminal-cell surface integration must be explicit and tested.

## Compatibility and limitations

The terminal is an early compatibility layer. Combining-mark/grapheme shaping, text selection, clipboard integration, mouse modifiers, and broad VT compatibility remain incomplete. Rio-VT is included as an evaluation/migration path; it is not yet the active production parser/screen engine. Yazi can now be launched in a managed PTY from the Files entry, and Steam can be started as an external GUI process. Neither capability has been validated on the user's real Linux machine yet. Native Settings TUI, agent integration, GUI window embedding, and desktop-entry discovery, favorites, categories, and basic child-process supervision are implemented. Process-group tracking improves common fork-and-exit GUI launchers, but D-Bus-activated applications may still outlive the tracked group. Authoritative cross-compositor native-window lifecycle tracking, reliable D-Bus activation/window association, AppImage discovery, and terminal-entry routing remain unimplemented.
