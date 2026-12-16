# Internal to the bounded capture worker. Send window messages only to the
# verified private window. Never move the cursor or synthesize system input.
param([IntPtr]$Window, [int]$Owner, [string]$Desktop)
$ErrorActionPreference = 'Stop'
if ($Desktop -cnotmatch '^git-rustle-bench-[0-9a-f]{32}$') { throw 'Expected private desktop' }
[GitRustle.Bench.WindowCapture]::Verify($Window,$Owner,$Desktop)
Add-Type @'
using System;
using System.Runtime.InteropServices;
namespace GitRustle.Bench {
public static class TitleBar {
    public struct Point { public int X, Y; }
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr window, ref Point point);
    [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr window);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr window);
    [DllImport("user32.dll")] public static extern IntPtr SendMessageTimeoutW(IntPtr window, uint message,
        IntPtr wParam, IntPtr lParam, uint flags, uint timeout, out IntPtr result);
}
}
'@
function Send-TitleMessage([uint32]$Message, [int]$Param, [int]$Position) {
    [GitRustle.Bench.WindowCapture]::Verify($Window,$Owner,$Desktop)
    $result = [IntPtr]::Zero
    if ([GitRustle.Bench.TitleBar]::SendMessageTimeoutW($Window,$Message,$Param,$Position,2,1500,[ref]$result) -eq [IntPtr]::Zero) {
        throw "Window did not respond to message $Message"
    }
    $result.ToInt32()
}
function Invoke-TitleArea([int]$X, [int]$Hit, [int]$Y = 27, [switch]$Click, [switch]$DoubleClick) {
    $rect = [GitRustle.Bench.WindowCapture+Rect]::new()
    if (![GitRustle.Bench.WindowCapture]::GetClientRect($Window,[ref]$rect)) { throw 'No client bounds' }
    $scale = [GitRustle.Bench.WindowCapture]::GetDpiForWindow($Window) / 96.0
    $point = [GitRustle.Bench.TitleBar+Point]::new()
    $point.X = [int]($X * $scale)
    if ($X -lt 0) { $point.X += $rect.Right }
    $point.Y = [int]($Y * $scale)
    # GPUI uses the last mouse position to resolve WM_NCHITTEST.
    $client = ($point.Y -shl 16) -bor $point.X
    if (![GitRustle.Bench.TitleBar]::ClientToScreen($Window,[ref]$point)) { throw 'Invalid window origin' }
    $screen = ($point.Y -shl 16) -bor ($point.X -band 0xffff)
    $null = Send-TitleMessage 0x0200 0 $client
    $actual = Send-TitleMessage 0x0084 0 $screen
    if ($actual -ne $Hit) { throw "Title bar at ($X, $Y) returned $actual, expected $Hit" }
    if ($DoubleClick) {
        $null = Send-TitleMessage 0x00A3 $actual $screen
    } elseif ($Click) {
        $null = Send-TitleMessage 0x00A1 $actual $screen
        $null = Send-TitleMessage 0x00A2 $actual $screen
    }
}
function Wait-TitleState([bool]$Maximized, [bool]$Minimized) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        Start-Sleep -Milliseconds 40
        if ([GitRustle.Bench.TitleBar]::IsZoomed($Window) -eq $Maximized -and
            [GitRustle.Bench.TitleBar]::IsIconic($Window) -eq $Minimized) { return }
    } while ($timer.Elapsed.TotalSeconds -lt 2)
    throw "Window state did not reach maximized=$Maximized minimized=$Minimized"
}

# The title bar must both report the right hit and allow native default handling.
$rect = [GitRustle.Bench.WindowCapture+Rect]::new()
if (![GitRustle.Bench.WindowCapture]::GetClientRect($Window,[ref]$rect)) { throw 'No client bounds' }
$width = $rect.Right * 96 / [GitRustle.Bench.WindowCapture]::GetDpiForWindow($Window)
$repoX = if ($width -ge 1200) { 225 } else { 108 }
Invoke-TitleArea 25 2                  # HTCAPTION over the logo
Invoke-TitleArea ($repoX - 33) 1       # HTCLIENT over the sidebar toggle
Invoke-TitleArea $repoX 2 -Y 18        # Repository name
Invoke-TitleArea $repoX 2 -Y 39        # Repository path
Invoke-TitleArea ($repoX + 120) 2 -Y 18 # Space beside the name
Invoke-TitleArea -137 1                # HTCLIENT over the theme toggle
Invoke-TitleArea -95 8 -Click          # HTMINBUTTON
Wait-TitleState $false $true
$null = Send-TitleMessage 0x0112 0xf120 0  # WM_SYSCOMMAND / SC_RESTORE
Wait-TitleState $false $false
Invoke-TitleArea -57 9 -Click          # HTMAXBUTTON
Wait-TitleState $true $false
Invoke-TitleArea -57 9 -Click
Wait-TitleState $false $false
Invoke-TitleArea -255 2 -DoubleClick   # HTCAPTION in the blank strip
Wait-TitleState $true $false
Invoke-TitleArea 25 2 -DoubleClick
Wait-TitleState $false $false
Invoke-TitleArea -19 20 -Click         # HTCLOSE, caller checks normal exit
