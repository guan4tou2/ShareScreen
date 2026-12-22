"""Short-lived, opt-in inbound exception for exactly one disposable QA listener."""
import base64
import ipaddress
import re
import subprocess


def command(folder, exe, local, peer, port):
    if not re.fullmatch(r"ShareScreen-Test-[0-9a-f]{16}", folder) or not re.fullmatch(
            r"paired_hosts-[0-9a-f]+\.exe", exe):
        raise ValueError("Expected staged test executable")
    if not all(ipaddress.IPv4Address(ip).is_link_local for ip in (local, peer)) or local == peer:
        raise ValueError("Requires distinct link-local IPv4 addresses")
    if not 1024 <= port <= 65535 or port == 53001:
        raise ValueError("Expected temporary listener")
    return fr"""
$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'
$path=(Get-Item -LiteralPath (Join-Path $env:TEMP '{folder}\{exe}')).FullName
$listener=Get-NetTCPConnection -LocalAddress '{local}' -LocalPort {port} -State Listen
$process=Get-Process -Id $listener.OwningProcess
if ($process.Path -ne $path) {{ throw 'Wrong listener' }}
$adapter=Get-NetAdapter -InterfaceIndex (Get-NetIPAddress -IPAddress '{local}').InterfaceIndex
if ($adapter.InterfaceDescription -notmatch 'USB4|Thunderbolt') {{ throw 'Wrong interface' }}
$name='{folder}'
try {{
 New-NetFirewallRule -Name $name -DisplayName $name -Direction Inbound -Action Allow -Program $path -Protocol TCP -LocalPort {port} -LocalAddress '{local}' -RemoteAddress '{peer}' -InterfaceAlias $adapter.Name -Profile Public -PolicyStore ActiveStore | Out-Null
 [Console]::WriteLine('READY')
 $null=$process.WaitForExit(20000)
}} finally {{
 Get-NetFirewallRule -Name $name -PolicyStore ActiveStore | Remove-NetFirewallRule
 if (Get-NetFirewallRule -Name $name -PolicyStore ActiveStore -ErrorAction SilentlyContinue) {{ throw 'Cleanup failed' }}
 [Console]::WriteLine('REMOVED')
}}
"""


def open_rule(args, port):
    script = command(args.folder, args.exe, args.win_ip, args.mac_ip, port)
    ssh = ["ssh", "-T", "-o", "StrictHostKeyChecking=yes", "-o", "BatchMode=yes", "-o", "ConnectTimeout=6"]
    if args.socket:
        ssh.extend(["-S", args.socket])
    encoded = base64.b64encode(script.encode("utf-16le")).decode()
    return subprocess.Popen([*ssh, "--", args.windows, "powershell -NoProfile -NonInteractive -EncodedCommand " + encoded],
                            text=True, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE)
