#!/usr/bin/env python3
"""Bundle dependency notices from the locked local Cargo sources; no network access."""
import json
import pathlib
import shutil
import subprocess
import sys

root = pathlib.Path(__file__).resolve().parent.parent
output = pathlib.Path(sys.argv[1])
output.mkdir(parents=True, exist_ok=True)
metadata = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--locked", "--offline", "--format-version", "1", "--filter-platform", sys.argv[2]], cwd=root))
rows = ["# Rust dependency notices", "", "Includes the locked workspace dependency superset (both platforms).", "",
        "| Package | Version | Declared license |", "|---|---|---|"]
for package in sorted(metadata["packages"], key=lambda item: (item["name"], item["version"])):
    if package.get("source") is None:
        continue
    rows.append(f'| {package["name"]} | {package["version"]} | {package.get("license") or "see included notice"} |')
    source = pathlib.Path(package["manifest_path"]).parent
    dest = output / f'{package["name"]}-{package["version"]}'
    files = {p for pattern in ("LICENSE*", "COPYING*", "NOTICE*") for p in source.glob(pattern) if p.is_file()}
    if package.get("license_file"):
        files.add(source / package["license_file"])
    if files:
        dest.mkdir(exist_ok=True)
        for file in files:
            shutil.copyfile(file, dest / file.name)
(output / "RUST-DEPENDENCIES.md").write_text("\n".join(rows) + "\n")
# The Windows app embeds a few Phosphor icon glyphs (native/phosphor_icons.hpp).
if "windows" in sys.argv[2]:
    shutil.copyfile(root / "vendor/phosphor/LICENSE", output / "Phosphor-Icons-LICENSE.txt")
