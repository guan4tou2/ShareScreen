# Capture the ShareScreen workspace window on each sidebar tab, for the Mac/Windows comparison
# in docs/UI_GUIDELINES.md. Read-only: it switches tabs with WM_COMMAND (no keyboard or mouse
# input), captures only the ShareScreen window, and returns to Home.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File capture_windows_ui.ps1 [-Out <folder>]
#
# PrintWindow may ignore the window regions that clip Settings controls while scrolling, so a
# control drawn over the header or footer in a capture is not proof of a bug: check the real
# screen before reporting it.
param([string]$Out = "$env:LOCALAPPDATA\Temp\sharescreen-ui", [int]$SettingsPages = 4)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;using System.Runtime.InteropServices;
public static class SsUi{[StructLayout(LayoutKind.Sequential)]public struct R{public int l,t,r,b;}
[DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern IntPtr FindWindowW(string c,string t);
[DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr h,out R r);
[DllImport("user32.dll")]public static extern bool PrintWindow(IntPtr h,IntPtr dc,uint f);
[DllImport("user32.dll")]public static extern IntPtr SendMessageW(IntPtr h,uint m,IntPtr w,IntPtr l);
[DllImport("user32.dll")]public static extern bool PostMessageW(IntPtr h,uint m,IntPtr w,IntPtr l);}
"@
$window = [SsUi]::FindWindowW('ShareScreenManager', [NullString]::Value)
if ($window -eq [IntPtr]::Zero) { throw 'ShareScreen is not running, or its workspace window was never opened' }
New-Item -ItemType Directory -Force $Out | Out-Null
function Capture([string]$name) {
    Start-Sleep -Milliseconds 700
    $r = New-Object SsUi+R; [SsUi]::GetWindowRect($window, [ref]$r) | Out-Null
    $bitmap = New-Object Drawing.Bitmap ($r.r - $r.l), ($r.b - $r.t)
    $g = [Drawing.Graphics]::FromImage($bitmap); $dc = $g.GetHdc()
    [SsUi]::PrintWindow($window, $dc, 2) | Out-Null  # PW_RENDERFULLCONTENT
    $g.ReleaseHdc($dc); $bitmap.Save("$Out\windows-$name.png"); $g.Dispose(); $bitmap.Dispose()
    "$Out\windows-$name.png"
}
# Sidebar tab IDs in manager.cpp: 40 Home, 41 Screens, 43 Settings.
$WM_COMMAND = 0x111; $WM_MOUSEWHEEL = 0x20A
[SsUi]::SendMessageW($window, $WM_COMMAND, [IntPtr]41, [IntPtr]::Zero) | Out-Null; Capture 'displays'
[SsUi]::SendMessageW($window, $WM_COMMAND, [IntPtr]43, [IntPtr]::Zero) | Out-Null; Capture 'settings-0'
for ($i = 1; $i -le $SettingsPages; $i++) {
    [SsUi]::PostMessageW($window, $WM_MOUSEWHEEL, [IntPtr]((-120 * 6) -shl 16), [IntPtr]::Zero) | Out-Null
    Capture "settings-$i"
}
[SsUi]::SendMessageW($window, $WM_COMMAND, [IntPtr]40, [IntPtr]::Zero) | Out-Null; Capture 'home'
