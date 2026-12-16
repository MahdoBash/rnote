param([string]$Executable)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Threading;
public static class HighlightUI {
    [StructLayout(LayoutKind.Sequential)] public struct Box { public int Left,Top,Right,Bottom; }
    delegate bool EnumProc(IntPtr h, IntPtr arg);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc fn,IntPtr arg);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h,out Box r);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x,int y);
    [DllImport("user32.dll")] static extern void mouse_event(uint flag,uint x,uint y,uint d,UIntPtr e);
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr w);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr w,IntPtr z,int x,int y,int width,int height,uint flags);
    public static Box Place(IntPtr w) {
        SetWindowPos(w,IntPtr.Zero,35,10,900,700,0x40);
        SetForegroundWindow(w);
        Thread.Sleep(1000);
        Box r; GetWindowRect(w,out r);return r;
    }
    public static Box Popup(int pid) {
        Box result = new Box();
        EnumWindows((w,arg) => {
            uint owner; GetWindowThreadProcessId(w,out owner);
            Box r;
            if(owner==pid && IsWindowVisible(w) && GetWindowRect(w,out r) &&
               r.Right-r.Left>185 && r.Right-r.Left<510 && r.Bottom-r.Top>195)
                result = r;
            return true;
        },IntPtr.Zero);
        return result;
    }
    public static void Draw(int x,int y,int length) {
        SetCursorPos(x,y);Thread.Sleep(130);
        mouse_event(2,0,0,0,UIntPtr.Zero);Thread.Sleep(65);
        for(int i=0;i<length;i+=4) {SetCursorPos(x+i,y);Thread.Sleep(6);}
        mouse_event(4,0,0,0,UIntPtr.Zero);Thread.Sleep(600);
    }
}
'@
function Capture-Brush([string]$name) {
    $image = [Drawing.Bitmap]::new(900,700)
    $ctx = [Drawing.Graphics]::FromImage($image)
    $ctx.CopyFromScreen($rect.Left,$rect.Top,0,0,$image.Size)
    $image.Save((Join-Path $pwd "brush-$name.png"))
    $ctx.Dispose()
    $image.Dispose()
}
$env:GSK_RENDERER='cairo'
$log=Join-Path $pwd 'brush-test.txt'
$app=Start-Process $Executable -PassThru -RedirectStandardError $log
try {
    Start-Sleep -Seconds 8
    $app.Refresh()
    $rect=[HighlightUI]::Place($app.MainWindowHandle)
    Capture-Brush 'start'
    # Existing handwriting must remain visible under a highlighter pass.
    [HighlightUI]::Draw(($rect.Left+392),($rect.Top+306),120)
    [HighlightUI]::Draw(($rect.Left+50),($rect.Top+150),0)
    Capture-Brush 'styles'
    $popup=[HighlightUI]::Popup($app.Id)
    if ($popup.Right -le 0) {throw 'Could not locate Brush Styles popup'}
    $x=($popup.Left+$popup.Right)/2
    [HighlightUI]::Draw($x,($popup.Bottom-52),0)
    [HighlightUI]::Draw(($rect.Left+320),($rect.Top+306),255)
    Capture-Brush 'highlight'
    [HighlightUI]::Draw(($rect.Left+50),($rect.Top+150),0)
    $popup=[HighlightUI]::Popup($app.Id)
    [HighlightUI]::Draw($x,($popup.Bottom-188),0)
    [HighlightUI]::Draw(($rect.Left+320),($rect.Top+378),255)
    Capture-Brush 'after'
    if ($app.HasExited) { throw 'Brush app stopped' }
    $bm=[Drawing.Bitmap]::new((Join-Path $pwd "brush-after.png"))
    $yellow=0
    $dark=0
    $under=0
    for($x=355;$x -lt 520;$x++) {
        for($y=280;$y -lt 400;$y++) {
            $p=$bm.GetPixel($x,$y)
            if($p.R -gt 220 -and $p.G -gt 190 -and $p.B -gt 70 -and $p.B -lt 195){$yellow++}
            if($p.R -lt 130 -and $p.B -lt 130 -and $y -gt 355){$dark++}
            if($p.R -lt 130 -and $p.B -lt 130 -and $y -ge 302 -and $y -le 310){$under++}
        }
    }
    $bm.Dispose()
    Write-Output "Observed $yellow translucent yellow pixels, $under dark pixels under the highlight and $dark dark pen pixels"
    if ($yellow -lt 650 -or $under -lt 35 -or $dark -lt 45) {throw 'Missing highlight or original pen'}
} finally {
    if (!$app.HasExited) { Stop-Process -Id $app.Id }
    Get-Content $log | Select-Object -Last 12
}
