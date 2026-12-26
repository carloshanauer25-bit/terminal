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

The desktop has PTY-backed launch paths for Terminal and Files (Yazi). An optional development window adapter lists native compositor windows and exposes focus, close, fullscreen, and move-to-workspace actions in the workspace manager. Its current implementation speaks Niri IPC when `NIRI_SOCKET` is present, but this is isolated as a replaceable development adapter. No product-level application or desktop feature may require Niri; the intended standalone environment will use Terminal Desktop's own lightweight window-management layer. Window PIDs are associated with launch records when their process group is retained; otherwise, the registry falls back to desktop-entry StartupWMClass, desktop ID, or executable basename. The Applications page reflects a matching native window as RUNNING. Its application registry discovers visible `.desktop` entries from XDG user/system data directories and Flatpak export directories, parses command arguments and common field codes, and launches programs directly without a shell. Registry metadata includes stable desktop-entry IDs, categories, keywords, icon names, persistent favorites, and per-app process status. Favorites are stored under the user's XDG config directory. The launcher rescans when opened and offers a manual refresh; the Applications page supports category filtering and favorite management. The registry supervises launched child processes and, on Unix, places each launch in its own process group. It continues tracking the group after the initial launcher exits, so common GUI applications that fork a long-lived child are not immediately reported as closed. This is still process-group supervision, not authoritative native-window tracking: applications activated through a separate D-Bus service may outlive the group and require a later desktop-integration backend. Discovered GUI applications' native windows remain managed by the system compositor. Steam is also available as a built-in external-app proof of concept and now uses the same process-group supervisor as discovered GUI applications. External GUI launches are not represented as fake internal egui windows. Browser is not implemented. The current Settings page only exposes a small set of live prototype controls; a native Settings TUI is still future work. The old dashboard/page implementation is not the product specification and should be removed or replaced as the terminal-native app runtime develops.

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

GUI compatibility is an important adoption feature, but it is not the default application model. Steam is the first external-app launch proof of concept: the desktop starts the executable, keeps a child-process handle, and notices process exit. The first goal is reliable discovery from XDG desktop entries, launching, process supervision, and return-to-desktop behavior for external apps and games. AppImage downloads without an installed desktop entry are not discovered automatically yet. Entries marked `Terminal=true` are currently skipped until the registry can route those apps into managed PTY sessions; the first registry iteration focuses on graphical applications. Deeper window integration should be evaluated separately for Wayland and X11. The current Niri IPC adapter is temporary development scaffolding only. The application runtime and desktop UI must remain compositor-neutral. A minimal Terminal-owned window manager/compositor is a later milestone; until then, an optional host adapter may be used for development testing. Process-group association is best-effort and cannot identify applications activated by an already-running D-Bus service or games launched later by a separate Steam process. Wayland's application isolation means arbitrary native windows cannot simply be reparented into an egui surface; any embedded mode needs a supported compositor/protocol strategy. Until then, a well-managed external window is preferable to a fake embedded view.

### Agents

Agents should be exposed as a first-class terminal-native application. The initial integration should focus on a clear interface for tasks, tool permissions, execution output, cancellation, and audit history. Agents must not receive unrestricted shell/file/system access by default. Tool access should be explicit, scoped, and user-approved.

## Integration sequence

1. **Stabilize the terminal host.** Keep the standalone terminal and desktop terminal view sharing one engine; improve input, selection, clipboard, mouse reporting, and resize behavior.
2. **Establish the application runtime.** The first registry now provides stable discovered-app descriptors, categories, keywords, persistent favorites, process supervision, and exit/failure status. Next, unify built-in TUI modules and external GUI launch specifications behind the same launch interface before adding more app-specific branches to the window manager.
3. **Deliver real TUI applications.** Integrate Yazi through a managed PTY, then build Settings and environment controls as native TUIs. Remove placeholder app screens that imply integrations are complete.
4. **Make the experience discoverable.** Build a searchable launcher, onboarding/help, command palette, keyboard shortcut reference, and customization UI with sensible defaults.
5. **Add agent integration.** Start with a permission-aware agent TUI and a narrow tool API; add more capabilities only with clear approvals and logs.
6. **Deliver GUI compatibility.** First implement external GUI/game discovery, launching, process tracking, and workspace awareness. Research and prototype Wayland/X11 window integration independently; do not block the terminal-native product on universal embedding.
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
