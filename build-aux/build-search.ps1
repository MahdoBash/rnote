$ErrorActionPreference = 'Stop'
$vs = & "$([Environment]::GetFolderPath('ProgramFilesX86'))\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (!$vs) { throw 'Windows SDK compiler missing' }
$vc = Join-Path $vs 'VC\Auxiliary\Build\vcvars64.bat'
New-Item -ItemType Directory -Force search-bin/tessdata | Out-Null
cmd /c "call ""$vc"" && cl /nologo /std:c++20 /EHsc /O2 /MT /permissive- build-aux\ink-reader.cpp /Fe:search-bin\ink-reader.exe /link windowsapp.lib"
if ($LASTEXITCODE) { throw 'Failed to compile ink recognizer' }
$revision = '87416418657359cb625c412a48b6e1d6d41c29bd'
foreach ($file in 'eng.traineddata','ara.traineddata','LICENSE') {
    curl.exe -fsSL --retry 4 "https://raw.githubusercontent.com/tesseract-ocr/tessdata_fast/$revision/$file" -o "search-bin/tessdata/$file"
    if ($LASTEXITCODE) { throw "Missing $file" }
}
