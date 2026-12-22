"""Fixed ShareScreen QA signals only. No remote command payloads from status files."""
import argparse
import re
import subprocess
import time

PHASES = ("START", "INPUT_ABC", "INPUT_ZH", "VIDEO")
STATES = ("READY", "CONNECTED", "INPUT_SENT", "MANUAL_INPUT", "VIDEO_ON",
          "RECEIVER_READY", "BLOCKED", "WAITING")


def parse_state(data):
    if data.startswith((b'\xff\xfe', b'\xfe\xff')):
        value = data.decode("utf-16", errors="replace")
    else:
        value = data.decode("utf-8-sig", errors="replace")
    words = value.strip().split()
    return words[0] if words and words[0] in STATES else "UNKNOWN"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--windows", required=True)
    parser.add_argument("--socket")
    parser.add_argument("--send", choices=PHASES)
    parser.add_argument("--wait", choices=STATES)
    parser.add_argument("--timeout", type=int, default=90)
    args = parser.parse_args()
    if not re.fullmatch(r"[A-Za-z0-9_.]+@[a-zA-Z0-9.-]+", args.windows):
        parser.error("use user@host")
    ssh = ["ssh", "-T", "-o", "StrictHostKeyChecking=yes", "-o", "BatchMode=yes", "-o", "ConnectTimeout=6"]
    if args.socket:
        ssh += ["-S", args.socket]
    ssh += ["--", args.windows]
    def current_state():
        return parse_state(subprocess.check_output([*ssh,
            r'if exist %TEMP%\ShareScreen-QA-status.txt (type %TEMP%\ShareScreen-QA-status.txt) else (echo WAITING)'], timeout=12))

    if args.send:
        expected = {"START": "READY", "INPUT_ABC": "CONNECTED", "INPUT_ZH": "CONNECTED", "VIDEO": "INPUT_SENT"}
        current = current_state()
        if current != expected[args.send]:
            parser.error(f"cannot send {args.send} while Windows reports {current}")
        subprocess.run([*ssh, fr"""powershell -NoProfile -Command "[IO.File]::WriteAllText((Join-Path $env:TEMP 'ShareScreen-QA-go.txt'),'{args.send}')" """], check=True, timeout=12)
    deadline = time.monotonic() + min(300, max(0, args.timeout))
    last = None
    while True:
        state = current_state()
        if state != last:
            print(state, flush=True)
            last = state
        if state in ("UNKNOWN", "BLOCKED", "MANUAL_INPUT"):
            return 2
        if not args.wait or state == args.wait:
            return 0
        if time.monotonic() >= deadline:
            return 1
        time.sleep(2)


if __name__ == "__main__":
    raise SystemExit(main())
