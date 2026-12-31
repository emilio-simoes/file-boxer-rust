#!/usr/bin/env python3
"""Downloads the crates to a folder, and empties the ones that Linux does not use, which are most of the size.

Usage: vendor.py <folder>. It writes the configuration that makes Cargo use the folder.
"""

import json
import pathlib
import shutil
import subprocess
import sys
import tomllib

folder = pathlib.Path(sys.argv[1])
print(subprocess.check_output(["cargo", "vendor", "--locked", "--versioned-dirs", str(folder)], text=True))

metadata = json.loads(
    subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version=1", "--filter-platform=x86_64-unknown-linux-gnu"]
    )
)
used = {f"{package['name']}-{package['version']}" for package in metadata["packages"]}

for crate in folder.iterdir():
    if crate.name in used:
        continue
    manifest = (crate / "Cargo.toml").read_text(encoding="utf-8")
    checksum = json.loads((crate / ".cargo-checksum.json").read_text())
    shutil.rmtree(crate)
    crate.mkdir()
    # Cargo still reads its manifest, and needs the files that it names.
    (crate / "Cargo.toml").write_text(manifest, encoding="utf-8")
    parsed = tomllib.loads(manifest)
    targets = [parsed.get("lib", {}), *(target for kind in ("bin", "example", "test", "bench") for target in parsed.get(kind, []))]
    paths = {target.get("path") for target in targets} | {"src/lib.rs", parsed["package"].get("build")}
    for path in paths:
        if isinstance(path, str):
            (crate / path).parent.mkdir(parents=True, exist_ok=True)
            (crate / path).touch()
    (crate / ".cargo-checksum.json").write_text(json.dumps({"files": {}, "package": checksum["package"]}))
