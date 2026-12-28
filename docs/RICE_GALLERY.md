# Rice Gallery

The Rice Gallery is a first-class product feature. Its purpose is to make a polished terminal-native desktop available immediately, without requiring users to understand every theme, border, glyph, dock, sidebar, spacing, and layout setting.

A rice is a curated, versioned appearance preset. It is not merely a color theme. A complete rice can eventually coordinate:

- TUIOS look settings: theme, borders, gaps, sidebar, dock, glyphs and supported layout defaults;
- terminal-host appearance: font, font size, cursor and supported rendering preferences;
- dashboard composition: widget arrangement, density and visual treatment;
- bundled app presentation: supported terminal app themes and shell prompt styling;
- optional wallpapers or background artwork where the platform supports them.

The first implementation deliberately starts with TUIOS-native .look.toml files. The pinned TUIOS baseline already supports applying a look, embedding themes and glyph sets, and safely refusing unsupported or unsafe settings. Do not invent a parallel configuration format for settings TUIOS already owns.

## User experience

The Gallery should be reachable from first-run onboarding and from Settings > Appearance > Rice Gallery.

Each preset card should show:
- a real preview image captured from the actual TUIOS layout;
- name, short description, dark/light label and tags;
- compatibility status for the installed engine version;
- an optional includes summary.

Selecting a preset opens a detail view with a larger preview and two actions:
- Preview temporarily previews the look without committing it.
- Apply rice installs and applies the preset.

Applying a preset must:
1. Check the preset manifest and required engine version.
2. Validate every included file before writing anything.
3. Show a concise change summary and identify settings that would be taken over.
4. Back up the current appearance/config state.
5. Apply atomically where possible; never leave a half-applied rice.
6. Offer Undo / Restore previous look immediately afterward.
7. Preserve unrelated user settings, keybindings, shell configuration, hooks, hosts and scripts.

The Gallery must never silently execute shell scripts, install packages, change the user's shell, overwrite personal dotfiles, or alter security/lock-screen settings. Any future optional integrations must be separately listed, permission-gated, and opt-in.

## Built-in starter collection

The initial bundled collection lives in the rices directory:

| Preset | Character | Base TUIOS theme |
|---|---|---|
| Obsidian Minimal | Warm charcoal, parchment and restrained gold | gilt |
| Boreal Night | Deep blue with mint and violet accents | boreal |
| Paper Mono | Warm light surfaces and clean borders | dune |

These are real TUIOS look files, not screenshots or mock configuration. They are the first appearance layer, not yet complete terminal-host/dashboard/app bundles.

## Rice package format

The catalog is rices/catalog.json. Each entry points to a .look.toml file in the same directory. The manifest is intentionally small and versioned. Future package versions may add:

- preview — path to an actual screenshot;
- components — explicit list of included appearance layers;
- assets — checksummed, locally bundled assets;
- compatibility — minimum product and engine versions;
- optional_integrations — opt-in app/theme integrations.

A package must not contain arbitrary install hooks. If a future rice needs external dependencies, show them as separate optional actions rather than running them as part of Apply.

## Distribution and updates

Built-in rices ship with the application and work offline. A future online gallery may offer community rices, but remote packages must be signed or checksum-verified, validated against an allowlisted schema, and reviewed before they can be installed. The app must distinguish built-in, community, and user-created rices.

User-created rices should be exportable as a package and importable from a local file. Import must validate paths, size limits, schema version and compatibility before installation.

## Current implementation boundary

The repository now contains the starter catalog and three TUIOS-native look files. The product-level Gallery UI, preview capture pipeline, atomic apply/rollback orchestration, and full multi-layer rice format are follow-up implementation work. Until those exist, these files can be applied through the pinned TUIOS engine's native look apply command; they should not be described as a finished in-app Gallery.
