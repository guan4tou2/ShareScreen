#!/usr/bin/env python3
"""Fail packaging when a Windows PE imports a DLL absent from Windows or its folder."""
import pathlib
import re
import subprocess
import sys

inspector, *artifacts = sys.argv[1:]
system = {"kernel32.dll", "ntdll.dll", "user32.dll", "gdi32.dll", "gdiplus.dll", "oleacc.dll", "d3d11.dll", "d2d1.dll", "dxgi.dll", "shell32.dll",
          "comdlg32.dll", "advapi32.dll", "ole32.dll", "windowscodecs.dll", "oleaut32.dll", "mfplat.dll",
          "mf.dll", "mfreadwrite.dll", "ws2_32.dll", "iphlpapi.dll", "bcrypt.dll",
          "bcryptprimitives.dll", "crypt32.dll", "secur32.dll", "ucrtbase.dll"}
for artifact in artifacts:
    path = pathlib.Path(artifact)
    output = subprocess.check_output([inspector, "-p", str(path)], text=True)
    if not re.search(r"Subsystem\s+00000002\s+\(Windows GUI\)", output):
        raise SystemExit(f"Expected GUI executable: {path}")
    imports = re.findall(r"DLL Name:\s*(\S+)", output)
    if not imports:
        raise SystemExit(f"No PE import inventory: {path}")
    bundled = {p.name.lower() for p in path.parent.iterdir() if p.is_file()}
    missing = [dll for dll in imports if dll.lower() not in system | bundled
               and not dll.lower().startswith(("api-ms-win-", "ext-ms-win-"))]
    if missing:
        raise SystemExit(f"Unbundled runtime for {path}: {missing}")
    print(f"PASS {path.name}: GUI executable; {len(imports)} imports available in Windows or package")
