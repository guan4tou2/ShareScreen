"""Stage a verified, ephemeral paired_hosts binary and exercise both directions."""
import argparse
import hashlib
import pathlib
import re
import secrets
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--windows", required=True)
    parser.add_argument("--socket")
    parser.add_argument("--mac-ip")
    parser.add_argument("--win-ip")
    parser.add_argument("--binary", type=pathlib.Path, required=True)
    parser.add_argument("--exe", type=pathlib.Path, required=True)
    parser.add_argument("--workspace", type=pathlib.Path)
    parser.add_argument("--loopback-only", action="store_true")
    parser.add_argument("--temporary-rule", action="store_true")
    args = parser.parse_args()
    if not args.loopback_only and not (args.mac_ip and args.win_ip):
        parser.error("supply both link-local addresses or --loopback-only")
    if not re.fullmatch(r"[A-Za-z0-9_.]+@[a-zA-Z0-9.-]+", args.windows):
        parser.error("use user@host")
    if not re.fullmatch("paired_hosts-[0-9a-f]+[.]exe", args.exe.name):
        parser.error("expected Windows paired_hosts test executable")
    if not args.binary.is_file() or not re.fullmatch("paired_hosts-[0-9a-f]+", args.binary.name):
        parser.error("expected local paired_hosts test executable")
    folder = "ShareScreen-Test-" + secrets.token_hex(8)
    digest = hashlib.sha256(args.exe.read_bytes()).hexdigest()
    flags = ["-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=yes", "-o", "ConnectTimeout=10"]
    if args.socket:
        flags.extend(["-o", "ControlPath=" + args.socket])

    def remote(cmd):
        return subprocess.check_output(["ssh", "-T", *flags, "--", args.windows, cmd], timeout=25)

    # Require the SFTP destination to be the same user TEMP used by the test.
    def stage(binary, name, expected):
        path = f"AppData/Local/Temp/{folder}/{name}"
        subprocess.run(["scp", "-q", *flags, "--", str(binary.resolve()), args.windows + ":" + path],
                       timeout=120, check=True)
        hashes = remote(fr'certutil -hashfile "%TEMP%\{folder}\{name}" SHA256')
        if expected.encode() not in hashes.lower().split():
            raise RuntimeError("remote SHA-256 mismatch")

    remote(fr'cmd /d /c mkdir "%TEMP%\{folder}"')
    try:
        stage(args.exe, args.exe.name, digest)
        print("PASS staged SHA-256", digest, flush=True)
        ui_ok = True
        if args.workspace:
            stage(args.workspace, "workspace.exe", hashlib.sha256(args.workspace.read_bytes()).hexdigest())
            try:
                output = remote(fr'cmd /d /c "%TEMP%\{folder}\workspace.exe"')
                ui_ok = b"ShareScreen workspace errors=0" in output
            except subprocess.CalledProcessError as error:
                print(error.output.decode("utf-8","replace")[:600],flush=True)
                ui_ok=False
            except subprocess.SubprocessError:
                ui_ok = False
            print("PASS" if ui_ok else "FAIL", "Windows workspace fixture", flush=True)
        cmd = [sys.executable, str(ROOT / "scripts/test_two_hosts.py"),
               "--binary", str(args.binary.resolve()), "--exe", args.exe.name, "--folder", folder,
               "--windows", args.windows]
        cmd.extend(["--loopback-only"] if args.loopback_only else
                   ["--mac-ip", args.mac_ip, "--win-ip", args.win_ip])
        if args.temporary_rule:
            cmd.append("--temporary-rule")
        if args.socket:
            cmd.extend(["--socket", args.socket])
        return subprocess.call(cmd) or int(not ui_ok)
    finally:
        if args.workspace:
            remote(fr'if exist "%TEMP%\{folder}\workspace.exe" del /q "%TEMP%\{folder}\workspace.exe"')
        remote(fr'cmd /d /c del /q "%TEMP%\{folder}\{args.exe.name}"')
        remote(fr'cmd /d /c rmdir "%TEMP%\{folder}"')


if __name__ == "__main__":
    raise SystemExit(main())
