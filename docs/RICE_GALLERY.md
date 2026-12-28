# Rice Gallery

Launch with `rice gallery` or `rice pick`. The terminal-native Gallery renders a live preview from the selected package's palette, font metadata and widget configuration.

## Complete package format

Catalog schema v2 points to `rices/packages/<id>/` folders containing `manifest.json` (version, identity, palette, font/widget metadata and file allow-list), `look.toml` (native TUIOS appearance), `desktop.toml` (workspace/dashboard), `widgets.toml` (enablement/order), and `terminal.toml` (font family and optional font file). Optional `fonts/` and `assets/` files can be allow-listed. Built-ins do not redistribute font binaries.

## Controls

- Up/Down: select; preview updates.
- Enter: package details.
- A: apply; TUIOS validates and confirms its native look, then supported desktop/widget/font settings are merged.
- U: ask TUIOS to remove its active look and restore the saved desktop settings backup.
- /: search; I: import a package folder; E: export a package folder; Q: quit.

Import/export use portable folders. Import validates version, ID, required files, safe relative paths, regular files, duplicate IDs and a 50 MiB limit. Only allow-listed files are copied. No scripts run or software is installed. Only allow-listed settings merge; unrelated settings are preserved. Optional fonts are loaded by the host on its next launch. The live preview uses package data rather than fabricated screenshots; full-window screenshot capture remains separate work.

Run `python scripts/validate-rices.py` to validate catalog, manifests, TOML and TUIOS look format.
