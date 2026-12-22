"""Run the isolated paired-host suite from macOS. No interactive agent required."""
import argparse
import hashlib
import ipaddress
import json
import os
from pathlib import Path
import re
import secrets
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]


def unique_link(text):
    ips = {str(ipaddress.IPv4Address(v)) for v in re.findall(r'(?<![\d.])169\.254\.\d+\.\d+(?![\d.])', text)}
    if len(ips) != 1:
        raise ValueError("Expected one link-local address per adapter")
    return ips.pop()


def build(windows):
    cmd = ["cargo", "test", "--locked", "--release", "-p", "sharescreen-session",
           "--test", "paired_hosts", "--no-run", "--message-format=json"]
    if windows:
        cmd.extend(["--target", "x86_64-pc-windows-gnullvm"])
    result = subprocess.run(cmd, check=False, stdout=subprocess.PIPE, text=True, timeout=900)
    files = []
    for line in result.stdout.splitlines():
        record = json.loads(line)
        if record["reason"] == "compiler-message":
            print(record["message"]["rendered"], file=sys.stderr)
        if record.get("executable") and record["target"]["name"] == "paired_hosts":
            files.append(record["executable"])
    result.check_returncode()
    if len(files) != 1:
        raise ValueError("Missing paired_hosts artifact")
    return files[0]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--windows", default=os.environ.get("WINDOWS_HOST"))
    parser.add_argument("--socket", default=os.environ.get("SSH_SOCKET"))
    parser.add_argument("--bridge", default="bridge0")
    parser.add_argument("--temporary-rule", action="store_true")
    args = parser.parse_args()
    if not re.fullmatch(r"[A-Za-z0-9_.]+@[a-zA-Z0-9.-]+", args.windows or ""):
        parser.error("Supply --windows user@host or WINDOWS_HOST")
    if not re.fullmatch(r"bridge[0-9]+", args.bridge):
        parser.error("Invalid bridge")
    os.chdir(ROOT)
    path = ROOT / "target" / "dual" / (secrets.token_hex(8) + ".json")
    path.parent.mkdir(parents=True, exist_ok=True)
    print("Report", path, flush=True)
    report = {"suite": "isolated", "started": int(time.time()), "passed": False, "results": []}
    try:
        report["stage"] = "build"
        mac, win = build(False), build(True)
        report["sha256"] = [hashlib.sha256(Path(f).read_bytes()).hexdigest() for f in (mac, win)]
        workspace = path.with_suffix(".exe")
        subprocess.run([os.environ["CXX_x86_64_pc_windows_gnullvm"], "-std=c++17", "-static",
                        "crates/sharescreen-windows/native/tests/workspace.cpp", "-o", str(workspace),
                        "-luser32", "-lgdi32", "-lgdiplus", "-loleacc", "-loleaut32", "-lshell32", "-lcomdlg32", "-lcomctl32",
                        "-lole32", "-luxtheme", "-ldwmapi", "-luuid"], check=True, timeout=90)
        report["stage"] = "addresses"
        ssh = ["ssh", "-T", "-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=yes", "-o", "ConnectTimeout=8"]
        opt = []
        if args.socket:
            ssh.extend(["-S", args.socket])
            opt = ["--socket", args.socket]
        mac_ip = unique_link(subprocess.check_output(["ipconfig", "getifaddr", args.bridge], text=True, timeout=5))
        query = """powershell -NoProfile -NonInteractive -Command "Get-NetAdapter | Where-Object { $_.Status -eq 'Up' -and $_.InterfaceDescription -match 'USB4|Thunderbolt' } | ForEach-Object { Get-NetIPAddress -InterfaceIndex $_.ifIndex -AddressFamily IPv4 -AddressState Preferred | Select-Object -ExpandProperty IPAddress }" """
        win_ip = unique_link(subprocess.check_output([*ssh, "--", args.windows, query], timeout=30).decode("ascii", "ignore"))
        if mac_ip == win_ip:
            raise ValueError("Duplicate address")
        report["stage"] = "paired_hosts"
        cmd = [sys.executable, "scripts/dual/run.py", "--windows", args.windows, *opt,
               "--workspace", str(workspace), "--binary", mac, "--exe", win, "--mac-ip", mac_ip, "--win-ip", win_ip]
        if args.temporary_rule:
            cmd.append("--temporary-rule")
        with subprocess.Popen(cmd, stdout=subprocess.PIPE, text=True) as proc:
            for line in proc.stdout:
                print(line, end="", flush=True)
                if line.startswith(("PASS ", "FAIL ")):
                    report["results"].append(line.strip())
            report["passed"] = proc.wait() == 0 and len(report["results"]) == 6 and all(
                line.startswith("PASS ") for line in report["results"])
        return int(not report["passed"])
    finally:
        path.with_suffix(".exe").unlink(missing_ok=True)
        report["finished"] = int(time.time())
        path.write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n")


if __name__ == "__main__":
    raise SystemExit(main())
