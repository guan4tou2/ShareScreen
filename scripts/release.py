"""Validate release metadata, generate notes and independently check uploaded assets."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

FILES = ("ShareScreen-Mac.dmg", "ShareScreenSetup-Windows-x64.exe")
DIST = Path("dist")


def check(condition, message):
    if not condition:
        raise ValueError(message)


def metadata(version, changelog, stable):
    check(re.fullmatch(r"(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)", version), "Invalid VERSION")
    section = re.search(r"^## " + re.escape(version) + r"(?: [^\n]*)?\n(.*?)(?=^## |\Z)", changelog, re.M | re.S)
    check(section and section[1].strip(), "Missing changelog entry")
    return "v" + version + ("" if stable else "-dev"), section[1].strip()


def verify(folder, tag):
    receipt = json.loads((folder / "verification.json").read_text())
    check("v" + receipt["version"] == tag and set(receipt["packages"]) == set(FILES), "Version or files mismatch")
    sums = ""
    for name in FILES:
        path = folder / name
        data = path.read_bytes()
        digest = hashlib.sha256(data).hexdigest()
        check(data and receipt["packages"][name] == {"bytes":len(data), "sha256":digest}, name)
        sums += f"{digest}  {name}\n"
    check((folder / "SHA256SUMS").read_text() == sums, "Invalid SHA256SUMS")
    return sums


def main():
    stable = os.getenv("SHARESCREEN_STABLE") == "1"
    version = Path("VERSION").read_text().strip()
    tag, notes = metadata(version, Path("CHANGELOG.md").read_text(encoding="utf-8"), stable)
    if sys.argv[1] == "prepare":
        packages = json.loads(subprocess.check_output(["cargo","metadata","--locked","--no-deps","--format-version","1"]))
        check(all(p["version"] == version for p in packages["packages"]), "Cargo version mismatch")
        if stable:
            check(os.getenv("GITHUB_REF") == "refs/heads/main" and os.getenv("APPROVED_TAG") == tag,
                  "Run on main and enter the exact stable tag after hardware acceptance")
        elif os.getenv("GITHUB_REF_TYPE") == "tag":
            check(os.environ["GITHUB_REF_NAME"] == tag, "Development tag must match VERSION")
        if "GITHUB_OUTPUT" in os.environ:
            with open(os.environ["GITHUB_OUTPUT"], "a") as output:
                print("tag=" + tag, file=output)
        print(tag)
    elif sys.argv[1] == "notes":
        sums = verify(DIST, tag)
        state = "正式版，已簽章並完成 macOS 公證。" if stable else "測試版，尚未正式簽章或公證，需雙機驗收。"
        Path("release-notes.md").write_text(
            f"{state}\n\n{notes}\n\nmacOS Apple Silicon 請下載 DMG，Windows x64 請下載 EXE。\n\n"
            f"## SHA-256\n~~~\n{sums}~~~\n\n建置提交 `{os.environ['GITHUB_SHA']}`\n", encoding="utf-8")
    elif sys.argv[1] == "remote":
        assets = json.load(sys.stdin)["assets"]
        expected = {name:"sha256:"+hashlib.sha256((DIST/name).read_bytes()).hexdigest()
                    for name in (*FILES, "SHA256SUMS", "verification.json")}
        check({a["name"]:a["digest"] for a in assets if a["state"]=="uploaded"} == expected, "Remote checksum mismatch")
    else:
        raise ValueError("Unknown command")


if __name__ == "__main__":
    main()
