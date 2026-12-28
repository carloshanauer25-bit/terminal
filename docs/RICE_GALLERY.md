# Rice Gallery

The Rice Gallery is a first-class product feature: users should be able to start with a polished terminal-native desktop without learning every theme, border, glyph, dock, sidebar, spacing and layout setting.

A **rice** is a curated, versioned appearance preset, not merely a color theme. The long-term package can coordinate:
- TUIOS look settings and embedded terminal color themes;
- terminal-host font, cursor and rendering preferences;
- dashboard composition, widgets and visual density;
- bundled terminal app presentation and shell prompt styling;
- optional wallpaper/background assets where supported.

## Built-in collection

The application bundles 21 offline-ready presets in `rices/`. The catalog is `rices/catalog.json`; every entry references a TUIOS-native `.look.toml` file.

| Style family | Presets |
|---|---|
| Core | Obsidian Minimal, Boreal Night, Paper Mono |
| Popular palettes | Tokyo Night, Catppuccin Mocha, Catppuccin Latte, Dracula, Nord Frost |
| Warm and natural | Gruvbox Dark, Gruvbox Light, Everforest, Forest Terminal, Amber CRT |
| Soft and expressive | Rosé Pine, Midnight Sakura, Synthwave '84, Monokai Pro |
| Classic color systems | Solarized Dark, Solarized Light |
| Accessibility | High Contrast Dark, High Contrast Light |

Each bundled look includes a theme palette and chrome accent where applicable, plus a considered border, gap and sidebar treatment. The collection works offline; no remote gallery lookup is required to browse or apply these bundled files.

## Using the presets today

The bundled `oursh` shell exposes a small command:

```sh
rice pick
rice list
rice apply tokyo-night
rice current
rice remove
```

- `rice pick` shows a numbered interactive list and lets the user choose by number or ID.
- `rice list` reads the local catalog.
- `rice apply <id>` passes the selected bundled look file to TUIOS's native `look apply` flow.
- `rice current` delegates to `tuios look show`.
- `rice remove` delegates to `tuios look remove`.

TUIOS remains responsible for validating a look, showing its change summary, asking before taking over conflicting appearance settings, saving prior values and restoring them on removal. The rice helper does not add `--yes` or `--take-over`; it must not silently take over a user's config. The standalone CI bundle places `rices/` beside the executables so the list and apply commands work offline.

For Kitty mode, the same shell command works when the rice directory is available beside the shell or supplied through `TERMINAL_RICE_DIR`, and the TUIOS CLI is bundled beside the shell or available on `PATH`.

## Gallery experience to build into the product

The in-app Gallery should be reachable from first-run onboarding and Settings > Appearance > Rice Gallery. It should provide:
- searchable/filterable cards by light/dark, style family, tags and accessibility;
- **real previews** captured from the running TUIOS interface, never invented mock screenshots;
- a detail page with palette swatches, border/sidebar/dock treatment and compatibility;
- temporary preview, apply, and restore previous look;
- built-in, community and user-created sections;
- import/export for user-created packages.

The initial implementation ships the data and working shell entry points. The full in-app Gallery, screenshot capture pipeline, and host/dashboard layers are not yet implemented.

## Safety and package rules

Applying a preset must:
1. Validate the manifest, format version, compatibility and every included file before writing.
2. Show a concise change summary and identify settings that would be taken over.
3. Preserve a backup and offer Undo / Restore previous look.
4. Preserve unrelated user settings, keybindings, shell configuration, hooks, hosts and scripts.
5. Never silently execute shell scripts, install packages, change the user's shell, overwrite personal dotfiles, or alter security/lock-screen settings.

The current TUIOS native look format already rejects settings that run programs or name arbitrary files/folders, and its apply/remove flow manages appearance-setting takeovers. The product should reuse that mechanism rather than implement a second config writer.

Future community packages must be schema-validated and checksum/signature-verified before installation. Any external dependencies must be listed as separate, explicit opt-in actions. Imported packages must reject path traversal, oversized assets, unsupported schema versions and incompatible engine versions.

## Validation

`scripts/validate-rices.py` checks:
- catalog JSON and schema version;
- unique preset IDs and safe local filenames;
- valid TOML syntax and TUIOS look format version;
- embedded theme ID / selected theme consistency;
- complete catalog metadata and no orphaned look files.

The cross-platform bundle workflow runs this validator and copies the catalog plus all look files into the standalone payload. TUIOS itself remains the authority for runtime validation and applying a look.

## Current boundary

Implemented:
- 21 curated, offline-ready TUIOS look files and catalog entries;
- bundled shell commands to list, apply, inspect and remove looks;
- CI validation and packaging of the preset collection.

Still to build:
- in-app Gallery UI and real screenshot previews;
- live temporary preview inside the app;
- complete multi-layer rice packages for host, dashboard/widgets and app presentation;
- user import/export UI and optional community gallery;
- polished first-run onboarding that lets the user choose a rice.
