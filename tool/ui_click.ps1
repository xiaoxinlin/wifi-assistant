# Clicks a point of the running app's client area, or scrolls the wheel
# there (development aid).
#   powershell -File ui_click.ps1 -X 47 -Y 100
#   powershell -File ui_click.ps1 -X 600 -Y 400 -Wheel -360 -Count 5
param(
  [int]$X,
  [int]$Y,
  [int]$Wheel = 0,
  [int]$Count = 1
)
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class WinClick {
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint dx, uint dy, int d, UIntPtr e);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  public struct POINT { public int X; public int Y; }
}
"@
[WinClick]::SetProcessDPIAware() | Out-Null
$p = Get-Process wifi_assistant -ErrorAction SilentlyContinue |
  Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
if (-not $p) { Write-Error "wifi_assistant is not running"; exit 1 }
$h = $p.MainWindowHandle
[WinClick]::SetForegroundWindow($h) | Out-Null
$pt = New-Object WinClick+POINT
$pt.X = $X; $pt.Y = $Y
[WinClick]::ClientToScreen($h, [ref]$pt) | Out-Null
[WinClick]::SetCursorPos($pt.X, $pt.Y) | Out-Null
Start-Sleep -Milliseconds 200
if ($Wheel -ne 0) {
  for ($i = 0; $i -lt $Count; $i++) {
    [WinClick]::mouse_event(0x0800, 0, 0, $Wheel, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 120
  }
  Write-Output "wheeled $Wheel x$Count at client ($X,$Y)"
} else {
  [WinClick]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
  [WinClick]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
  Write-Output "clicked client ($X,$Y) -> screen ($($pt.X),$($pt.Y))"
}
