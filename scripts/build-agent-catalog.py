#!/usr/bin/env python3
"""Produce a read-only catalog from a reviewed Agency Agents checkout. Never execute templates."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import yaml

PIN = "dca2ec4dfad654e7e0b355786aa79566ecdeb7d1"

def build(source: Path, include_instructions: bool = False) -> dict:
    source = source.resolve()
    revision = subprocess.check_output(["git", "-C", str(source), "rev-parse", "HEAD"], text=True).strip()
    if revision != PIN:
        raise ValueError("Unreviewed Agency Agents revision; review and update PIN explicitly")
    if subprocess.check_output(["git", "-C", str(source), "status", "--porcelain"], text=True).strip():
        raise ValueError("Reference checkout is modified")
    divisions = json.loads((source / "divisions.json").read_text())["divisions"]
    license_text = (source / "LICENSE").read_text()
    entries = []
    for division, meta in sorted(divisions.items()):
        folder = source / division
        if folder.resolve().parent != source:
            raise ValueError("Invalid division")
        for file in sorted(folder.glob("*.md")):
            if file.is_symlink() or file.resolve().parent != folder.resolve():
                raise ValueError("Unexpected file path")
            raw = file.read_bytes()
            text = raw.decode("utf-8")
            if not text.startswith("---\n"):
                continue
            _, front, body = text.split("---\n", 2)
            data = yaml.safe_load(front)
            if not isinstance(data, dict) or not all(isinstance(data.get(k), str) and data[k].strip() for k in ("name", "description")):
                raise ValueError(f"Invalid template metadata: {file.name}")
            entries.append({
                "id": f"{division}/{file.stem}",
                "division": division,
                "name": data["name"],
                "description": data["description"],
                "source_path": file.relative_to(source).as_posix(),
                "sha256": hashlib.sha256(raw).hexdigest(),
                "permissions": [],
            })
            if include_instructions:
                entries[-1]["instructions"] = body
    if len({e["id"] for e in entries}) != len(entries):
        raise ValueError("Duplicate template ID")
    return {"schema_version": 1, "source": "https://github.com/msitarzewski/agency-agents", "revision": revision, "license": license_text, "divisions": divisions, "templates": entries}

def main():
    p = argparse.ArgumentParser()
    p.add_argument("--source", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--include-instructions", action="store_true", help="Include inert template text for the native review screen")
    args = p.parse_args()
    catalog = build(args.source, args.include_instructions)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(catalog, ensure_ascii=False, indent=2) + "\n")
    print(f"{len(catalog['templates'])} templates / {len(catalog['divisions'])} divisions; no permissions granted")

if __name__ == "__main__":
    main()
