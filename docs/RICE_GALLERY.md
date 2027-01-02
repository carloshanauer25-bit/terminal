# Rice Gallery

Launch with `rice gallery` or `rice pick`. The terminal-native Gallery renders a live preview from each package's palette, font metadata and widget configuration.

## Complete package format

Catalog schema v2 points to `rices/packages/<id>/` folders. Each package contains `manifest.json` (version, identity, palette, font/widget metadata and an explicit file allow-list), `look.toml` (native TUIOS appearance), `desktop.toml` (workspace/dashboard), `widgets.toml` (enablement/order), and `terminal.toml` (font family and optional font file). Optional `fonts/**` and `assets/**` files are included when listed in the manifest. Built-ins reference installed system fonts and do not redistribute font binaries.

## Portable .rice files

Export writes a single `.rice` package. The format has a versioned magic header, bounded file count, UTF-8 relative paths and explicit byte lengths. Import accepts either a package folder or a `.rice` file. It verifies the manifest/file-list match, rejects duplicate or traversal paths, rejects symlinks in folder imports, caps packages at 50 MiB, and installs atomically from a staging directory. No scripts are run and no software is installed.

Applying a package first lets TUIOS validate and confirm the native look, then merges an explicit desktop-settings allow-list while preserving unrelated settings. Allow-listed font and asset files are installed beneath the user's data directory; the selected terminal font is wired to the host font loader and is picked up on the next host launch. Asset directories are retained per rice for widget/dashboard consumers. No untrusted package content is executed.

## Controls

- Up/Down: select; preview updates.
- Enter: package details.
- A: apply; TUIOS validates and confirms its native look, then supported desktop/widget/font settings are merged.
- U: restore the previous desktop settings backup.
- /: search; I: import folder or .rice archive; E: export .rice archive; Q: quit.

Run `python scripts/validate-rices.py` to validate catalog, manifests, TOML and TUIOS look format.
