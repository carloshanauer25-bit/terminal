#!/usr/bin/env python3
"""Validate the bundled offline rice catalog and its TUIOS look files."""

from __future__ import annotations

import json
import pathlib
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parents[1]
RICE_DIR = ROOT / "rices"
CATALOG = RICE_DIR / "catalog.json"


def fail(message: str) -> None:
    print(f"rice validation: {message}", file=sys.stderr)
    raise SystemExit(1)


def main() -> None:
    try:
        catalog = json.loads(CATALOG.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        fail(f"cannot read catalog: {error}")

    if catalog.get("schema_version") != 1:
        fail("unsupported catalog schema_version")

    presets = catalog.get("presets")
    if not isinstance(presets, list) or len(presets) < 20:
        fail("expected at least 20 curated presets")

    ids: set[str] = set()
    referenced: set[pathlib.Path] = set()
    for preset in presets:
        if not isinstance(preset, dict):
            fail("every preset must be an object")
        preset_id = preset.get("id")
        filename = preset.get("file")
        if not isinstance(preset_id, str) or not preset_id:
            fail("preset is missing an id")
        if preset_id in ids:
            fail(f"duplicate preset id: {preset_id}")
        ids.add(preset_id)
        if not isinstance(filename, str) or pathlib.Path(filename).name != filename:
            fail(f"{preset_id}: file must be a local filename")
        if not filename.endswith(".look.toml"):
            fail(f"{preset_id}: file must end in .look.toml")
        look_path = (RICE_DIR / filename).resolve()
        if look_path.parent != RICE_DIR.resolve() or not look_path.is_file():
            fail(f"{preset_id}: missing or unsafe look path {filename}")
        referenced.add(look_path)
        try:
            look = tomllib.loads(look_path.read_text(encoding="utf-8"))
        except (OSError, tomllib.TOMLDecodeError) as error:
            fail(f"{preset_id}: invalid TOML: {error}")

        if look.get("look") != 1:
            fail(f"{preset_id}: look format version must be 1")
        appearance = look.get("appearance", {})
        if not isinstance(appearance, dict):
            fail(f"{preset_id}: appearance must be a table")
        theme = look.get("theme")
        selected_theme = appearance.get("theme")
        if theme:
            theme_id = theme.get("id")
            if not isinstance(theme_id, str) or selected_theme != f"look-{theme_id}":
                fail(f"{preset_id}: embedded theme id and appearance.theme do not match")
        elif not isinstance(selected_theme, str) or not selected_theme:
            fail(f"{preset_id}: must select a built-in or embedded theme")

        for key in ("name", "tagline", "appearance", "tags", "theme"):
            if key not in preset:
                fail(f"{preset_id}: catalog is missing {key}")

    unreferenced = sorted(
        path.name for path in RICE_DIR.glob("*.look.toml") if path.resolve() not in referenced
    )
    if unreferenced:
        fail(f"unreferenced look files: {', '.join(unreferenced)}")

    print(f"Validated {len(presets)} rice presets and {len(referenced)} TUIOS look files.")


if __name__ == "__main__":
    main()
