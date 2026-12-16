"""Exercise two already staged paired_hosts test binaries. No installation or real input."""
import argparse
import ipaddress
import os
import re
import signal
import subprocess
import time


def link(value):
    ip = ipaddress.IPv4Address(value)
    if not (ip.is_link_local or ip.is_loopback):
        raise argparse.ArgumentTypeError("use link-local or loopback IPv4")
    return str(ip)


def hello(process):
    for line in process.stdout:
        if "PUBLIC " in line:
            return line.rstrip().split("PUBLIC ", 1)[1].split(" ", 1)
    raise RuntimeError("test did not start")


def endpoint(args, remote, address):
    flags = ["--ignored", "--nocapture", "--test-threads=1"]
    command = [args.binary, *flags]
    if remote:
        command = ["ssh", "-T", "-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=yes"]
        if args.socket:
            command.extend(["-S", args.socket])
        command.extend(["--", args.windows, (
            fr'cmd /d /c "cd /d %TEMP%\{args.folder} && set TEMP=%TEMP%\{args.folder}&& '
            f'set SS_TEST_ADDR={address}&& {args.exe} {" ".join(flags)}"'
        )])
    return subprocess.Popen(command, env=dict(os.environ, SS_TEST_ADDR=address),
                            text=True, stdin=subprocess.PIPE, stdout=subprocess.PIPE)


def test(args, source, destination, bind):
    start = time.monotonic()
    processes = []
    try:
        signal.alarm(30)
        server = endpoint(args, destination, bind + ":0")
        processes.append(server)
        addr, certificate = hello(server)
        if not re.fullmatch(re.escape(bind) + r":[0-9]{1,5}", addr):
            raise ValueError("unexpected test listener")
        client = endpoint(args, source, addr)
        processes.append(client)
        _, peer = hello(client)
        server.stdin.write(peer + "\n")
        server.stdin.flush()
        out = client.communicate(certificate + "\n", timeout=16)[0]
        server.communicate("\n", timeout=6)
        passed = not (server.returncode or client.returncode) and "ROUNDTRIP OK" in out
        print("PASS" if passed else "FAIL", "Windows" if source else "Mac", "→",
              "Windows" if destination else "Mac", f"{time.monotonic()-start:.2f}s including startup", flush=True)
        return passed
    finally:
        signal.alarm(0)
        for p in reversed(processes):
            if p.poll() is None:
                p.kill()
                p.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ["binary", "windows", "folder", "exe"]:
        parser.add_argument("--" + key, required=True)
    parser.add_argument("--socket")
    parser.add_argument("--mac-ip", type=link, required=True)
    parser.add_argument("--win-ip", type=link, required=True)
    args = parser.parse_args()
    if not re.fullmatch(r"ShareScreen-Test-[a-zA-Z0-9-]+", args.folder) or not re.fullmatch(
        r"paired_hosts-[0-9a-f]+\.exe", args.exe
    ):
        parser.error("expected isolated test folder and paired_hosts executable")
    if any(ipaddress.IPv4Address(ip).is_loopback for ip in [args.mac_ip, args.win_ip]):
        parser.error("direct tests require link-local addresses")

    def expired(*_):
        raise TimeoutError("test deadline")

    signal.signal(signal.SIGALRM, expired)
    ok = True
    for case in [(False, False, "127.0.0.1"), (True, True, "127.0.0.1"),
                 (False, True, args.win_ip), (True, False, args.mac_ip)]:
        try:
            ok &= test(args, *case)
        except (RuntimeError, OSError, subprocess.SubprocessError) as error:
            print("FAIL", error)
            ok = False
    return int(not ok)


if __name__ == "__main__":
    raise SystemExit(main())
