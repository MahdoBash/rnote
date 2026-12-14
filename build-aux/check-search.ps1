param([string]$Executable)
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
$img = [Drawing.Bitmap]::new(512,512)
$g = [Drawing.Graphics]::FromImage($img)
$g.Clear([Drawing.Color]::White)
$font = [Drawing.Font]::new("Arial",48,[Drawing.FontStyle]::Bold)
$g.DrawString("OXYGEN",$font,[Drawing.Brushes]::Black,70,190)
$g.Dispose()
$font.Dispose()
$lock = $img.LockBits([Drawing.Rectangle]::new(0,0,512,512),[Drawing.Imaging.ImageLockMode]::ReadOnly,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
$data = [byte[]]::new(512*512*4)
[Runtime.InteropServices.Marshal]::Copy($lock.Scan0,$data,0,$data.Length)
$img.UnlockBits($lock)
$img.Dispose()
[IO.File]::WriteAllBytes((Join-Path $pwd 'oxygen.rgba'),$data)
python build-aux/search-fixture.py
if ($LASTEXITCODE) {throw "Search fixture failed"}
$env:RNOTE_TRACE_FIND = "1"
$env:GSK_RENDERER = "cairo"
$log = Join-Path $pwd "search-test.txt"
$app = Start-Process $Executable -ArgumentList (Resolve-Path SearchTest.rnote).Path -RedirectStandardError $log -PassThru
function Send-SearchKeys([string]$keys) {
    [System.Windows.Forms.SendKeys]::SendWait($keys)
    Start-Sleep -Milliseconds 650
}
function Capture-Search([string]$name) {
    $rect = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bitmap = [Drawing.Bitmap]::new($rect.Width,$rect.Height)
    $ctx = [Drawing.Graphics]::FromImage($bitmap)
    $ctx.CopyFromScreen(0,0,0,0,$bitmap.Size)
    $bitmap.Save((Join-Path $pwd "search-$name.png"))
    $ctx.Dispose()
    $bitmap.Dispose()
}
try {
    Start-Sleep -Seconds 10
    $app.Refresh()
    if ($app.HasExited) {throw "Notebook did not open"}
    $ws = New-Object -ComObject WScript.Shell
    [void]$ws.AppActivate($app.Id)
    Start-Sleep -Milliseconds 550
    Send-SearchKeys '^f'
    Send-SearchKeys 'pulse'
    Capture-Search 'typed'
    Send-SearchKeys '{ENTER}'
    for ($i=0; $i -lt 90; $i++) {
        if ((Get-Content $log -Raw) -match 'scanned=2/2') {break}
        Start-Sleep -Milliseconds 500
    }
    $results = Get-Content $log -Raw
    if ($results -notmatch 'matches=2 .*current=1') {throw "Typed search did not navigate to second result"}
    Send-SearchKeys '+{ENTER}'
    Send-SearchKeys '^f'
    Send-SearchKeys 'oxygen'
    Capture-Search 'ocr'
    $last = Get-Content $log | Select-String 'Find:' | Select-Object -Last 1
    if ($last -notmatch 'matches=1 scanned=2/2 .*failed=false') {throw "Image was not found on page two"}
    Send-SearchKeys '^f'
    Send-SearchKeys 'hello'
    Capture-Search 'ink'
    $last = Get-Content $log | Select-String 'Find:' | Select-Object -Last 1
    Write-Output "Handwritten HELLO recognition on this host - $last"
    Send-SearchKeys '{ESC}'
    Capture-Search 'closed'
    Write-Output "PASS typed, navigation and offline English image search"
} finally {
    if (!$app.HasExited) { Stop-Process -Id $app.Id }
    Get-Content $log | Select-Object -Last 35
}
