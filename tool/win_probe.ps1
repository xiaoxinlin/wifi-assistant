# Reports what windows and threads the running app has (development aid).
Add-Type @"
using System;
using System.Text;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class Probe {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc p, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  public static List<string> Windows(uint pid) {
    var list = new List<string>();
    EnumWindows((h, l) => {
      uint p; GetWindowThreadProcessId(h, out p);
      if (p != pid) return true;
      var c = new StringBuilder(128); GetClassName(h, c, 128);
      var t = new StringBuilder(128); GetWindowText(h, t, 128);
      list.Add(h.ToInt64() + " class=" + c + " title=" + t + " visible=" + IsWindowVisible(h) + " minimized=" + IsIconic(h));
      return true;
    }, IntPtr.Zero);
    return list;
  }
}
"@
$p = Get-Process wifi_assistant -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $p) { Write-Output "not running"; exit 0 }
Write-Output "pid=$($p.Id) responding=$($p.Responding) threads=$($p.Threads.Count)"
[Probe]::Windows([uint32]$p.Id) | ForEach-Object { Write-Output $_ }
