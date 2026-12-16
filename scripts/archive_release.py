"""Keep a verified, local reinstall pair before publishing a new build."""
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import tempfile

PACKAGES = ("ShareScreen-Mac.dmg", "ShareScreenSetup-Windows-x64.exe")


def verify(root, receipt):
    for name in PACKAGES:
        source = root / name
        if source.is_symlink() or not source.is_file():
            raise ValueError(f"Invalid release file {name}")
        digest = hashlib.sha256(source.read_bytes()).hexdigest()
        if receipt["packages"][name]["sha256"] != digest:
            raise ValueError(f"Release checksum mismatch for {name}")


def archive(root):
    receipt = json.loads((root / "verification.json").read_text())
    version = receipt["version"]
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(-dev)?", version):
        raise ValueError("Invalid release version")
    verify(root, receipt)
    folder = root / "rollback"
    folder.mkdir(exist_ok=True)
    dest = folder / version
    if dest.exists():
        verify(dest, json.loads((dest / "verification.json").read_text()))
        return dest
    with tempfile.TemporaryDirectory(dir=folder) as tmp:
        stage = Path(tmp) / version
        stage.mkdir()
        for name in (*PACKAGES, "verification.json"):
            shutil.copy2(root / name, stage / name)
        verify(stage, receipt)
        (stage / "SHA256SUMS").write_text("".join(
            receipt["packages"][name]["sha256"] + "  " + name + "\n" for name in PACKAGES))
        os.rename(stage, dest)
    return dest


if __name__ == "__main__":
    print(archive(Path(__file__).resolve().parents[1] / "dist"))
