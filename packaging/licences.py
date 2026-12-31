#!/usr/bin/env python3
"""Writes the licences of the crates that are part of the applications, which most of them ask to be included."""

import json
import pathlib
import re
import subprocess
import sys

sys.stdout.reconfigure(encoding="utf-8", newline="\n")
host = re.search(r"^host: (.*)$", subprocess.check_output(["rustc", "-vV"], text=True), re.MULTILINE)[1]
metadata = json.loads(
    subprocess.check_output(["cargo", "metadata", "--locked", "--format-version=1", f"--filter-platform={host}"])
)
packages = {package["id"]: package for package in metadata["packages"]}
nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}

# Only what is linked into the applications: not the tools that build or test them.
members = set(metadata["workspace_members"])
pending, found = list(members), set()
while pending:
    identifier = pending.pop()
    if identifier in found:
        continue
    found.add(identifier)
    for dependency in nodes[identifier]["deps"]:
        if any(kind["kind"] is None for kind in dependency["dep_kinds"]):
            pending.append(dependency["pkg"])

texts, without = {}, []
for package in sorted((packages[identifier] for identifier in found - members), key=lambda item: item["name"]):
    folder = pathlib.Path(package["manifest_path"]).parent
    name = f"{package['name']} {package['version']}"
    files = sorted(
        path for path in folder.iterdir()
        if path.is_file() and re.match(r"(licen[cs]e|copying|copyright|notice|unlicense)", path.name, re.IGNORECASE)
        and path.suffix not in (".rs", ".toml")
    )
    if not files:
        without.append(f"{name}: {package['license'] or 'see its page'}, {package['repository'] or 'crates.io'}")
    for path in files:
        text = path.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n").strip()
        texts.setdefault(text, []).append(name)

print("FileBoxer includes the work of other people, under these licences.")
if without:
    print("\nThese crates only name their licence:\n")
    print("\n".join(without))
for text, names in texts.items():
    print(f"\n{'=' * 80}\n{', '.join(dict.fromkeys(names))}\n{'=' * 80}\n\n{text}")
