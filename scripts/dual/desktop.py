"""Drive an existing, authorized Windows -> Mac ShareScreen control session."""
import argparse
import base64
import hashlib
import os
from pathlib import Path
import re
import secrets
import subprocess
import time


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--windows", required=True)
    parser.add_argument("--socket")
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--ime", action="store_true")
    modes.add_argument("--forward", action="store_true")
    modes.add_argument("--connect", action="store_true")
    modes.add_argument("--inspect", action="store_true")
    modes.add_argument("--receive", action="store_true")
    modes.add_argument("--update",action="store_true",help="Replace the installed Windows build and start receiving")
    args = parser.parse_args()
    if args.update:
        args.receive=True
    if not re.fullmatch(r"[A-Za-z0-9_.]+@[a-zA-Z0-9.-]+", args.windows):
        parser.error("expected user@host")
    flags = ["-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=yes", "-o", "ConnectTimeout=6"]
    if args.socket:
        flags += ["-o", "ControlPath=" + args.socket]
    folder = "ShareScreen-Desktop-" + secrets.token_hex(8)
    root = Path(__file__).resolve().parents[2]
    os.chdir(root)
    work = root / "target" / "dual" / folder
    work.mkdir(parents=True)
    print(work, flush=True)
    exe = work / "desktop.exe"
    fixture = work / "ReceiverCheck"
    subprocess.run(["swiftc", "scripts/dual/ReceiverCheck.swift", "-o", fixture], check=True)
    subprocess.run([os.environ["CXX_x86_64_pc_windows_gnullvm"], "-std=c++17", "-static",
                    "scripts/dual/Desktop.cpp", "-o", exe, "-luser32"], check=True)
    if args.forward or args.ime:
        subprocess.run(["swiftc","scripts/dual/Forward.swift","-o",work/"forward"],check=True)
    mode = next((name for name in ("ime","forward","connect","inspect","update","receive") if getattr(args,name)), "reverse")
    digest = hashlib.sha256(exe.read_bytes()).hexdigest()

    def ssh(cmd):
        return subprocess.check_output(["ssh", "-T", *flags, "--", args.windows, cmd], timeout=25).decode("ascii", "ignore").strip()

    def powershell(body):
        script = f"""$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'
$name='{folder}'
$dir=Join-Path $env:TEMP $name
$file=Join-Path $dir 'desktop.exe'
{body}"""
        return ssh("powershell -NoProfile -NonInteractive -EncodedCommand " +
                   base64.b64encode(script.encode("utf-16le")).decode())

    def remote_state():
        return ssh(fr'cd /d "%TEMP%\{folder}" && if exist result (type result) else (echo WAIT)')

    def send(step):
        ssh(fr'cd /d "%TEMP%\{folder}" && echo {step}>pending && move /y pending step >nul')

    log = work / "steps.log"
    local = None

    def wait_for(expected, timeout=6):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            lines = log.read_text().splitlines()
            if lines and lines[-1] == expected:
                print(expected, flush=True)
                return
            if local.poll() is not None:
                break
            time.sleep(.08)
        raise RuntimeError(f"Expected {expected}, last state {lines[-1:]}, pad {remote_state()}")

    ssh(fr'mkdir "%TEMP%\{folder}"')
    try:
        subprocess.run(["scp", "-q", *flags, "--", exe, args.windows + ":AppData/Local/Temp/" + folder + "/desktop.exe"],
                       check=True, timeout=60)
        if args.update:
            installer = root/"dist/ShareScreenSetup-Windows-x64.exe"
            setup_hash = hashlib.sha256(installer.read_bytes()).hexdigest()
            agent_hash = hashlib.sha256((root/"dist/windows/ShareScreenAgent.exe").read_bytes()).hexdigest()
            subprocess.run(["scp","-q",*flags,"--",installer,args.windows+":AppData/Local/Temp/"+folder+"/setup.exe"],check=True,timeout=90)
            powershell(f"if ((Get-FileHash (Join-Path $dir 'setup.exe')).Hash -ne '{setup_hash}') {{throw 'installer mismatch'}}")
        powershell(f"""
if ((Get-FileHash $file).Hash -ne '{digest}') {{throw 'hash mismatch'}}
$user=[Security.Principal.WindowsIdentity]::GetCurrent().Name
$principal=New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Limited
$action=New-ScheduledTaskAction -Execute $file -WorkingDirectory $dir -Argument '{mode}'
$limit=New-ScheduledTaskSettingsSet -ExecutionTimeLimit (New-TimeSpan -Minutes 2) -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries
Register-ScheduledTask -TaskName $name -Action $action -Principal $principal -Settings $limit | Out-Null
Start-ScheduledTask -TaskName $name
""")
        verified=False
        for _ in range(90):
            state = remote_state()
            if state=="INSTALLED" and args.update:
                if verified:
                    time.sleep(.3)
                    continue
                powershell(fr"if ((Get-FileHash (Join-Path $env:LOCALAPPDATA 'Programs\ShareScreen\ShareScreenAgent.exe')).Hash -ne '{agent_hash}') {{throw 'updated hash mismatch'}}")
                verified=True
                send("VERIFIED")
                print("Verified installed Agent SHA-256",agent_hash,flush=True)
                time.sleep(1)
                continue
            if state != "WAIT":
                break
            time.sleep(.25)
        if args.connect and state=="CONNECTED":
            print("PASS Windows automatic discovery and control pad")
            return
        if (args.forward or args.ime) and state=="EDITOR":
            from mac_workspace import call, window
            pid=int(subprocess.check_output(["pgrep","-x","ShareScreenApp"]).strip())
            wid=window(pid,"ShareScreen 工作區")
            def ownership():
                tree=call("get_window_state",pid=pid,window_id=wid,include_screenshot=False)["tree_markdown"]
                if "狀態：控制中" not in tree:
                    raise RuntimeError("Control inactive")
                return "正在操作對方電腦" in tree
            if ownership():
                raise RuntimeError("Expected pointer on Mac")
            try:
                subprocess.run([work/"forward","enter"],check=True)
                time.sleep(.6)
                if remote_state()!="EDITOR" or not ownership():
                    raise RuntimeError("Windows ownership or editor focus not confirmed")
                subprocess.run([work/"forward","zh" if args.ime else "edit"],check=True)
                if args.ime:
                    time.sleep(.6)
                    if remote_state()=="LATIN" and ownership():
                        subprocess.run([work/"forward","toggle"],check=True)
                        time.sleep(.4)
                        if remote_state()!="LATIN" or not ownership():
                            raise RuntimeError("Windows focus lost before IME test")
                        subprocess.run([work/"forward","zh"],check=True)
                for _ in range(8):
                    state=remote_state()
                    if state not in ("EDITOR","LATIN"):
                        break
                    time.sleep(.2)
                if state!=("ZH_OK" if args.ime else "EDIT_OK"):
                    raise RuntimeError("Windows editor result: "+state)
            finally:
                # Each return burst covers only 180 input units. A remote
                # pointer may have moved farther while the IME was active.
                for burst in range(12):
                    if not ownership():
                        break
                    subprocess.run([work/"forward","return"],check=True)
                    time.sleep(.35)
                    print("Return burst", burst + 1, flush=True)
            if ownership():
                raise RuntimeError("Mac return failed")
            print("PASS Mac -> Windows Zhuyin 中文 -> Mac" if args.ime else "PASS Mac -> Windows EDIT abxc -> Mac")
            return
        if args.inspect and state=="UI_OK":
            print("PASS Windows active Mac mode, controls, arrangement, settings and diagnostics")
            return
        if args.receive and state=="RECEIVING":
            print("Windows receiver started",flush=True)
            return
        if state != "READY":
            raise RuntimeError("Windows desktop " + state)
        print("Windows ShareScreen control pad ready", flush=True)
        with log.open("w") as out:
            local = subprocess.Popen([fixture, "--automated"], stdout=out)
        for _ in range(80):
            if log.stat().st_size or local.poll() is not None:
                break
            time.sleep(.1)
        if log.read_text().strip() not in ("STATE click ZH", "STATE click ABC"):
            raise RuntimeError("Mac fixture not active")
        send("CLICK")
        time.sleep(.8)
        mode = log.read_text().splitlines()[-1]
        if mode not in ("STATE edit ZH", "STATE edit ABC"):
            raise RuntimeError("Mac click not confirmed: " + mode)
        send("ABC" if mode.endswith("ZH") else "KEEP")
        wait_for("STATE edit ABC")
        for step, expected in [("EDIT", "STATE shift_zh ABC"), ("SHIFT1", "STATE shift_abc ZH"),
                               ("SHIFT2", "STATE caps_zh ABC"), ("CAPS1", "STATE caps_abc ZH"),
                               ("CAPS2", "STATE shift_chord ABC"), ("CHORD", "PASS all")]:
            time.sleep(.7)
            if local.poll() is not None or not log.read_text().splitlines()[-1].startswith("STATE "):
                raise RuntimeError("Mac focus lost")
            send(step)
            wait_for(expected)
        if remote_state() != "DONE" or local.wait(timeout=2):
            raise RuntimeError("Desktop teardown not confirmed")
        print("PASS Windows pad -> Mac editor")
    finally:
        if local and local.poll() is None:
            local.terminate()
            local.wait(timeout=3)
        powershell("""
Set-Content -Path (Join-Path $dir 'step') -Value STOP -Encoding ascii
Start-Sleep -Milliseconds 500
$task=Get-ScheduledTask -TaskName $name -ErrorAction SilentlyContinue
if ($task) {
 if ($task.State -eq 'Running') {Stop-ScheduledTask -TaskName $name}
 Unregister-ScheduledTask -TaskName $name -Confirm:$false
}
foreach ($item in 'desktop.exe','setup.exe','step','pending','result','result.tmp') {
 $path=Join-Path $dir $item
 if (Test-Path -LiteralPath $path) {Remove-Item -LiteralPath $path}
}
[IO.Directory]::Delete($dir)
""")


if __name__ == "__main__":
    main()
