#!/usr/bin/env python3
"""Validate complete offline rice packages."""
from __future__ import annotations
import json,pathlib,sys,tomllib
ROOT=pathlib.Path(__file__).resolve().parents[1];RICE=ROOT/"rices"
def fail(s:str)->None:
 print(f"rice validation: {s}",file=sys.stderr);raise SystemExit(1)
def read(p:pathlib.Path):
 try:return json.loads(p.read_text(encoding="utf-8"))
 except (OSError,json.JSONDecodeError) as e:fail(f"cannot read {p}: {e}")
def safe(root:pathlib.Path,name:str)->pathlib.Path:
 p=pathlib.PurePosixPath(name)
 if p.is_absolute() or not p.parts or any(x in ("..",".") for x in p.parts):fail(f"unsafe path {name}")
 f=(root/pathlib.Path(*p.parts)).resolve()
 if root.resolve() not in f.parents or not f.is_file():fail(f"missing/unsafe package file {name}")
 return f
def main()->None:
 c=read(RICE/"catalog.json")
 if c.get("schema_version")!=2:fail("catalog must be schema v2")
 a=c.get("presets")
 if not isinstance(a,list) or len(a)<20:fail("expected at least 20 presets")
 ids=set()
 for p in a:
  i=p.get("id");rel=p.get("package")
  if not isinstance(i,str) or not i or i in ids:fail(f"missing/duplicate ID {i}")
  ids.add(i)
  if not isinstance(rel,str) or not rel.startswith("packages/") or ".." in pathlib.PurePosixPath(rel).parts:fail(f"{i}: unsafe package path")
  root=(RICE/rel).resolve()
  if RICE.resolve() not in root.parents:fail(f"{i}: package escaped root")
  m=read(root/"manifest.json")
  if m.get("package_version")!=1 or m.get("id")!=i:fail(f"{i}: manifest mismatch")
  files=m.get("files")
  if not isinstance(files,list) or len(files)!=len(set(files)):fail(f"{i}: invalid file list")
  for n in ("manifest.json","look.toml","desktop.toml","widgets.toml","terminal.toml"):
   if n not in files:fail(f"{i}: missing {n}")
  for n in files:
   f=safe(root,n)
   if f.suffix==".toml":
    try:tomllib.loads(f.read_text(encoding="utf-8"))
    except (OSError,tomllib.TOMLDecodeError) as e:fail(f"{i}: invalid TOML {n}: {e}")
  if tomllib.loads(safe(root,"look.toml").read_text(encoding="utf-8")).get("look")!=1:fail(f"{i}: invalid TUIOS look")
  if not isinstance(m.get("widgets"),list) or not m.get("font",{}).get("family"):fail(f"{i}: missing font/widgets")
  for k in ("name","tagline","appearance","tags","theme","accent"):
   if k not in p:fail(f"{i}: catalog missing {k}")
 print(f"Validated {len(ids)} complete rice packages.")
if __name__=="__main__":main()
