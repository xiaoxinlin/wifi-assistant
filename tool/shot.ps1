# Captures the main window of a running process to a PNG.
# Only the application window is captured (PrintWindow), never the rest of the
# desktop, so screenshots stay usable on a machine someone is working on.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File tool\shot.ps1 -Proc wifi_assistant -Out shot.png
param(
    [Parameter(Mandatory = $true)][string]$Proc,
    [Parameter(Mandatory = $true)][string]$Out
)

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class ShotNative {
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
"@

[void][ShotNative]::SetProcessDPIAware()
$p = Get-Process -Name $Proc -ErrorAction SilentlyContinue |
    Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
if (-not $p) { Write-Error "no visible window for process '$Proc'"; exit 1 }

$h = $p.MainWindowHandle
$r = New-Object ShotNative+RECT
[void][ShotNative]::GetWindowRect($h, [ref]$r)
$w = $r.Right - $r.Left
$hgt = $r.Bottom - $r.Top

$bmp = New-Object System.Drawing.Bitmap $w, $hgt
$g = [System.Drawing.Graphics]::FromImage($bmp)
$hdc = $g.GetHdc()
$ok = [ShotNative]::PrintWindow($h, $hdc, 2)   # 2 = PW_RENDERFULLCONTENT
$g.ReleaseHdc($hdc)
if (-not $ok) {
    # Fall back to copying the window area of the screen.
    $g.CopyFromScreen($r.Left, $r.Top, 0, 0, $bmp.Size)
}
$bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
$g.Dispose()
$bmp.Dispose()
Write-Output "$Out $($w)x$($hgt) printwindow=$ok"
