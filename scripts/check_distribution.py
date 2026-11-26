#!/usr/bin/env python3
"""Verify published development packages without installing or launching them."""
import hashlib
import json
import os
import pathlib
import plistlib
import subprocess
import tempfile
import zipfile


ROOT = pathlib.Path(__file__).resolve().parent.parent
DIST = ROOT / "dist"
GUIDES = {"QUICK_START.md", "CONNECTION_DETECTION.md", "HARDWARE_ACCEPTANCE.md",
          "PAIRING.md", "INSTALLATION.md"}


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def digest(path):
    checksum = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            checksum.update(chunk)
    return checksum.hexdigest()


def manifest(folder):
    result = {}
    for path in sorted(folder.rglob("*")):
        key = path.relative_to(folder).as_posix()
        if path.is_symlink():
            result[key] = {"symlink": os.readlink(path)}
        elif path.is_file():
            result[key] = {"sha256": digest(path)}
    return result


def run(*args):
    subprocess.run(args, check=True, capture_output=True, text=True)


def main():
    app = DIST / "ShareScreen.app"
    installer = DIST / "ShareScreenSetup-Windows-x64.exe"
    archive = DIST / "ShareScreenAgent-Windows-x64.zip"
    image = DIST / "ShareScreen-Mac.dmg"
    for path in [app, installer, archive, image]:
        require(path.exists(), f"Missing package: {path.name}")
    run("codesign", "--verify", "--deep", "--strict", str(app))
    with (app / "Contents/Info.plist").open("rb") as source:
        info = plistlib.load(source)
    expected_version = (ROOT / "VERSION").read_text().strip()
    require(info["CFBundleShortVersionString"] == expected_version
            and info["CFBundleVersion"] == expected_version + "-dev",
            "Mac app does not match VERSION; rebuild both packages")
    require(info["CFBundleVersion"].startswith(info["CFBundleShortVersionString"]),
            "Inconsistent Mac version metadata")
    require(digest(app / "Contents/Resources/Windows" / installer.name) == digest(installer),
            "Mac app bundles a different Windows installer")

    payload_root = DIST / "windows"
    payload = manifest(payload_root)
    require({"ShareScreenAgent.exe", "libunwind.dll", "VERSION.txt"} | GUIDES <= payload.keys(),
            "Windows payload is missing an executable, runtime or guide")
    require((payload_root / "VERSION.txt").read_text().strip() == expected_version,
            "Windows payload does not match VERSION")
    require((app / "Contents/Resources/Windows/VERSION.txt").read_text().strip() == expected_version,
            "Bundled Windows version does not match the app")
    require({"licenses/LLVM-MinGW-LICENSE.txt", "licenses/MinGW-runtime-COPYING.txt",
             "licenses/RUST-DEPENDENCIES.md"} <= payload.keys(),
            "Windows payload is missing required dependency notices")
    for name in payload:
        require(name in {"ShareScreenAgent.exe", "libunwind.dll", "VERSION.txt"} | GUIDES
                or name.startswith("licenses/"), f"Unexpected Windows payload: {name}")
        require("symlink" not in payload[name], f"Payload symlink: {name}")
    for name in GUIDES:
        require(digest(payload_root / name) == digest(ROOT / "docs" / name),
                f"Outdated installation guide: {name}")
    with zipfile.ZipFile(archive) as package:
        require(package.testzip() is None, "Corrupt Windows ZIP")
        names = [entry.filename for entry in package.infolist() if not entry.is_dir()]
        require(len(names) == len(set(names)), "Duplicate ZIP entries")
        require(set(names) == set(payload), "ZIP files differ from the installer payload")
        for name in names:
            require(hashlib.sha256(package.read(name)).hexdigest() == payload[name]["sha256"],
                    f"ZIP content differs: {name}")
    # The installer embeds these public payload files verbatim through include_bytes!.
    executable = installer.read_bytes()
    for name in payload:
        data = (payload_root / name).read_bytes()
        require(data and data in executable, f"Installer payload is absent or stale: {name}")
    print("PASS Windows installer, portable ZIP, runtime, notices and current guides")

    run("hdiutil", "verify", str(image))
    with tempfile.TemporaryDirectory(prefix="ShareScreen-package-check-") as temporary:
        mount = pathlib.Path(temporary) / "volume"
        mount.mkdir()
        attached = False
        try:
            run("hdiutil", "attach", "-readonly", "-nobrowse", "-mountpoint", str(mount), str(image))
            attached = True
            require(manifest(mount / "ShareScreen.app") == manifest(app),
                    "DMG app differs from the verified app")
            require((mount / "應用程式").is_symlink()
                    and os.readlink(mount / "應用程式") == "/Applications",
                    "Missing Applications drag-install shortcut")
            require(digest(mount / "開始使用.txt") == digest(ROOT / "docs/INSTALL_MAC.txt"),
                    "DMG contains outdated Mac instructions")
            require(digest(mount / "Windows 安裝程式" / installer.name) == digest(installer),
                    "DMG contains a different Windows installer")
            require((mount / "Windows 安裝程式/VERSION.txt").read_text().strip() == expected_version,
                    "DMG Windows version does not match the app")
        finally:
            if attached:
                run("hdiutil", "detach", str(mount))
    print("PASS read-only DMG contents, app signature and Windows installer copies")
    report = {"version": info["CFBundleVersion"], "packages": {
        path.name: {"bytes": path.stat().st_size, "sha256": digest(path)}
        for path in [image, installer, archive]
    }}
    # One checksum list, derived from the same digests as the receipt. A stray
    # hand-written list (e.g. SHA256SUMS.txt) could describe an older build.
    stray = sorted(path.name for path in DIST.glob("SHA256SUMS*") if path.name != "SHA256SUMS")
    require(not stray, f"Remove stale checksum files from dist: {', '.join(stray)}")
    (DIST / "SHA256SUMS").write_text("".join(
        f"{entry['sha256']}  {name}\n" for name, entry in report["packages"].items()))
    (DIST / "verification.json").write_text(json.dumps(report, indent=2) + "\n")
    print("PASS distribution; receipt: dist/verification.json, checksums: dist/SHA256SUMS")


if __name__ == "__main__":
    main()
