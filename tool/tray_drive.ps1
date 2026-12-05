# Drives the tray of the running app without touching the real mouse
# (development aid). The shell delivers a tray click as a message to the tray
# window; posting that message exercises everything past the click itself.
#   powershell -File tray_drive.ps1 -Action status|close|click|quit
param([Parameter(Mandatory = $true)][string]$Action)
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class TrayDrive {
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
}
"@
$p = Get-Process wifi_assistant -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $p) { Write-Output "not running"; exit 0 }
$tray = [TrayDrive]::FindWindow('WiFiAssistantTray', [NullString]::Value)
switch ($Action) {
  'status' {
    Write-Output "running pid=$($p.Id) mainVisible=$([TrayDrive]::IsWindowVisible($p.MainWindowHandle)) trayWindow=$($tray -ne 0)"
  }
  'close' {
    # The same as pressing the title bar's X.
    [void]$p.CloseMainWindow()
    Write-Output "asked to close"
  }
  'click' {
    # WM_APP+1 with WM_LBUTTONUP (0x0202) in lParam: a left click on the icon.
    [void][TrayDrive]::PostMessage($tray, 0x8001, [IntPtr]::Zero, [IntPtr]0x0202)
    Write-Output "tray clicked"
  }
  'quit' {
    # WM_COMMAND (0x0111) with the id of the menu's "退出".
    [void][TrayDrive]::PostMessage($tray, 0x0111, [IntPtr]3, [IntPtr]::Zero)
    Write-Output "quit chosen"
  }
}
