param([long]$WindowHandle)
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class WindowRegionCheck {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    public delegate bool EnumProc(IntPtr window, IntPtr data);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc callback, IntPtr data);
    [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr window, uint command);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr window, StringBuilder title, int count);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] public static extern IntPtr GetWindowLongPtrW(IntPtr window, int index);
    [DllImport("user32.dll")] public static extern IntPtr GetWindowDpiAwarenessContext(IntPtr w);
    [DllImport("user32.dll")] public static extern bool AreDpiAwarenessContextsEqual(IntPtr a, IntPtr b);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr w);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr w, int command);
    [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr w);
    [DllImport("user32.dll")] public static extern IntPtr MonitorFromWindow(IntPtr w, uint flags);
    [StructLayout(LayoutKind.Sequential)] public struct MonitorInfo {
        public int Size;
        public Rect Monitor, Work;
        public uint Flags;
    }
    [DllImport("user32.dll", EntryPoint="GetMonitorInfoW")] public static extern bool GetMonitorInfo(IntPtr monitor, ref MonitorInfo info);
    public static Rect WorkArea(IntPtr w) {
        var m = new MonitorInfo();
        m.Size = Marshal.SizeOf(typeof(MonitorInfo));
        if (!GetMonitorInfo(MonitorFromWindow(w, 2), ref m)) throw new Exception("Monitor lookup failed");
        return m.Work;
    }
    [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr w, uint msg, IntPtr wp, IntPtr lp);
    public static void CheckResize(IntPtr w, int l, int t, int r, int b) {
        int cx = (l+r)/2, cy = (t+b)/2;
        int[,] probes = { {l+2,cy,10}, {r-3,cy,11}, {cx,t+2,12}, {cx,b-3,15},
            {l+9,t+9,13}, {r-10,t+9,14}, {l+9,b-10,16}, {r-10,b-10,17} };
        for(int i=0; i<8; i++) {
            int point = (probes[i,0] & 65535) | (probes[i,1] << 16);
            long hit = SendMessageW(w, 0x84, IntPtr.Zero, new IntPtr(point)).ToInt64();
            if (hit != probes[i,2]) throw new Exception("Expected resize code " + probes[i,2] + ", got " + hit);
        }
    }
    public static IntPtr FindShadow(IntPtr owner) {
        IntPtr result=IntPtr.Zero;
        EnumWindows((window, data) => {
            var title=new StringBuilder(128); GetWindowTextW(window,title,title.Capacity);
            if (GetWindow(window,4)==owner && title.ToString()=="Rnote Shadow" && IsWindowVisible(window)) result=window;
            return true;
        },IntPtr.Zero);
        return result;
    }

    [DllImport("gdi32.dll")] public static extern IntPtr CreateRectRgn(int l, int t, int r, int b);
    [DllImport("gdi32.dll")] public static extern bool DeleteObject(IntPtr h);
    [DllImport("gdi32.dll")] public static extern bool PtInRegion(IntPtr h, int x, int y);
    [DllImport("user32.dll")] public static extern int GetWindowRgnBox(IntPtr w, out Rect box);
    [DllImport("user32.dll")] public static extern int GetWindowRgn(IntPtr w, IntPtr r);
}
'@
$region = [WindowRegionCheck]::CreateRectRgn(0, 0, 0, 0)
try {
    if ([WindowRegionCheck]::GetWindowRgn([IntPtr]$WindowHandle, $region) -le 0) {
        throw "The application has no native clipping region"
    }
    if ([WindowRegionCheck]::PtInRegion($region, 0, 0)) {
        throw "The transparent window corner has not been clipped"
    }
    if (-not [WindowRegionCheck]::PtInRegion($region, 100, 100)) {
        throw "The native region incorrectly clips window content"
    }
    Write-Output "Native rounded window clipping passed"
} finally { [void][WindowRegionCheck]::DeleteObject($region) }

$shadow = [WindowRegionCheck]::FindShadow([IntPtr]$WindowHandle)
if ($shadow -eq [IntPtr]::Zero) { throw "Visible native shadow was not created" }
$styles = [WindowRegionCheck]::GetWindowLongPtrW($shadow, -20).ToInt64()
if (($styles -band 0x080800a0) -ne 0x080800a0) { throw "Shadow must be layered, click-through and non-activating" }
Write-Output "Native click-through shadow passed"
Add-Type -AssemblyName System.Drawing
$rect = New-Object WindowRegionCheck+Rect
[void][WindowRegionCheck]::GetWindowRect([IntPtr]$WindowHandle, [ref]$rect)
# A one-pixel mismatch leaves a sliver of desktop between the app and shadow.
function Test-ShadowBounds([IntPtr]$owner) {
    $outer = New-Object WindowRegionCheck+Rect
    $visible = New-Object WindowRegionCheck+Rect
    $frame = New-Object WindowRegionCheck+Rect
    $decoration = [WindowRegionCheck]::FindShadow($owner)
    if (-not [WindowRegionCheck]::GetWindowRect($owner, [ref]$outer) -or
        -not [WindowRegionCheck]::GetWindowRect($decoration, [ref]$frame) -or
        [WindowRegionCheck]::GetWindowRgnBox($owner, [ref]$visible) -le 1) {
        throw "Unable to measure window and shadow"
    }
    [WindowRegionCheck]::CheckResize($owner, ($outer.Left+$visible.Left), ($outer.Top+$visible.Top),
        ($outer.Left+$visible.Right), ($outer.Top+$visible.Bottom))
    Write-Output "All four edges and corners accept resize drags"
    $left = $outer.Left + $visible.Left - $frame.Left
    $right = $frame.Right - $outer.Left - $visible.Right
    $top = $outer.Top + $visible.Top - $frame.Top
    $bottom = $frame.Bottom - $outer.Top - $visible.Bottom
    Write-Output "Native shadow margins in pixels $left $right $top $bottom"
    if ($left -le 0 -or $right -ne $left -or $top -ne $left -or $bottom -ne $left) {
        throw "Shadow margins differ on the measured window edges"
    }
}
Test-ShadowBounds ([IntPtr]$WindowHandle)
$x = [Math]::Max(0, $rect.Left - 20)
$y = [Math]::Max(0, $rect.Top - 20)
$bitmap = New-Object System.Drawing.Bitmap(($rect.Right - $x + 20), ($rect.Bottom - $y + 20))
$graphics = [System.Drawing.Graphics]::FromImage($bitmap)
try {
    $graphics.CopyFromScreen($x, $y, 0, 0, $bitmap.Size)
    $bitmap.Save((Join-Path $pwd "window-check.png"))
} finally { $graphics.Dispose(); $bitmap.Dispose() }

$hwnd = [IntPtr]$WindowHandle
$context = [WindowRegionCheck]::GetWindowDpiAwarenessContext($hwnd)
if (-not [WindowRegionCheck]::AreDpiAwarenessContextsEqual($context, [IntPtr](-4))) {
    throw "The installed Rnote window is not per-monitor DPI aware V2"
}
Write-Output "Per-monitor V2 verified, window DPI $([WindowRegionCheck]::GetDpiForWindow($hwnd))"
$region = [WindowRegionCheck]::CreateRectRgn(0, 0, 0, 0)
try {
    # Repeat because a stale rounded-region cache only fails after the first restore.
    foreach ($iteration in 1..2) {
        [void][WindowRegionCheck]::ShowWindowAsync($hwnd, 3)
        for ($i=0; $i -lt 50; $i++) {
            Start-Sleep -Milliseconds 120
            if ([WindowRegionCheck]::IsZoomed($hwnd) -and
                [WindowRegionCheck]::GetWindowRgn($hwnd, $region) -eq 0 -and
                [WindowRegionCheck]::FindShadow($hwnd) -eq [IntPtr]::Zero) { break }
        }
        if ($i -eq 50) { throw "The maximized window retained a clipping region or shadow" }
        Start-Sleep -Milliseconds 500
        $area = [WindowRegionCheck]::WorkArea($hwnd)
        [void][WindowRegionCheck]::GetWindowRect($hwnd, [ref]$rect)
        if ($rect.Left -gt $area.Left -or $rect.Top -gt $area.Top -or
            $rect.Right -lt $area.Right -or $rect.Bottom -lt $area.Bottom) {
            throw "Maximized window did not cover the work area"
        }
        $bitmap = New-Object System.Drawing.Bitmap(($area.Right - $area.Left), ($area.Bottom - $area.Top))
        $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
        try {
            $graphics.CopyFromScreen($area.Left, $area.Top, 0, 0, $bitmap.Size)
            $bitmap.Save((Join-Path $pwd "window-maximized-$iteration.png"))
        } finally { $graphics.Dispose(); $bitmap.Dispose() }
        [void][WindowRegionCheck]::ShowWindowAsync($hwnd, 9)
        for ($i=0; $i -lt 50; $i++) {
            Start-Sleep -Milliseconds 120
            if (-not [WindowRegionCheck]::IsZoomed($hwnd) -and
                [WindowRegionCheck]::GetWindowRgn($hwnd, $region) -gt 0 -and
                -not [WindowRegionCheck]::PtInRegion($region, 0, 0) -and
                [WindowRegionCheck]::PtInRegion($region, 100, 100) -and
                [WindowRegionCheck]::FindShadow($hwnd) -ne [IntPtr]::Zero) { break }
        }
        if ($i -eq 50) { throw "Restore did not bring back the rounded window and shadow" }
        Test-ShadowBounds $hwnd
        Write-Output "Full work area, unclipped maximized window and restore passed ($iteration)"
    }
} finally { [void][WindowRegionCheck]::DeleteObject($region) }
