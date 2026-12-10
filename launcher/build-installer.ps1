$ErrorActionPreference = 'Stop'
$l = 'D:\vilauncher\repos\kestrel-devbuild\launcher'
$srcRoot = 'D:\vilauncher\Kestrel v1.3.8'
$outExe = 'D:\vilauncher\Kestrel-Setup.exe'
$wpf = 'C:\Windows\Microsoft.NET\Framework64\v4.0.30319\WPF'
$fw = 'C:\Windows\Microsoft.NET\Framework64\v4.0.30319'

# 1. Build fresh Kestrel Launcher.exe first
& "$l\build.ps1" -Version '1.3.8.0'
if ($LASTEXITCODE -ne 0) { throw "Launcher build failed with exit $LASTEXITCODE" }

# 2. Build Installer stub exe
$refs = @(
    "/r:$wpf\PresentationFramework.dll",
    "/r:$wpf\PresentationCore.dll",
    "/r:$wpf\WindowsBase.dll",
    "/r:$fw\System.Xaml.dll",
    "/r:$fw\System.Windows.Forms.dll",
    "/r:$fw\System.dll",
    "/r:$fw\System.Core.dll",
    "/r:$fw\System.IO.Compression.dll",
    "/r:$fw\System.IO.Compression.FileSystem.dll"
)
Set-Location $l
New-Item -ItemType Directory -Force out | Out-Null
$stub = "$l\out\Kestrel-Setup-stub.exe"
& "$fw\csc.exe" /nologo /target:winexe /platform:x64 /win32icon:launcher.ico /resource:logo.png,logo.png /out:$stub $refs Installer.cs
if ($LASTEXITCODE -ne 0) { throw "Installer stub build failed with exit $LASTEXITCODE" }

# 3. Stage a clean redistributable payload (NO .bak files, NO personal configs/saves/cache/logs, NO 1 GB dlss5nr)
$stage = "$l\out\stage"
$zipPath = "$l\out\payload.zip"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
if (Test-Path $zipPath) { Remove-Item $zipPath -Force }
New-Item -ItemType Directory -Force "$stage\bin" | Out-Null

Copy-Item "$l\out\Kestrel Launcher.exe" "$stage\Kestrel Launcher.exe"
foreach ($f in @('launcher.ico', 'controls.example.ini', 'LICENSE.txt', 'NOTICE.txt')) {
    $p = Join-Path $srcRoot $f
    if (Test-Path $p) { Copy-Item $p (Join-Path $stage $f) }
}
$cargoBin = 'D:\vilauncher\repos\kestrel-devbuild\target\release\larp.exe'
if (-not (Test-Path $cargoBin)) { throw "Missing compiled binary: $cargoBin" }
Copy-Item $cargoBin "$stage\bin\kestrel.exe" -Force
foreach ($f in @('msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll')) {
    $p = Join-Path "$srcRoot\bin" $f
    if (Test-Path $p) { Copy-Item $p (Join-Path "$stage\bin" $f) }
}
foreach ($d in @('D3D12', 'shader-replace', 'fsr', 'dlss')) {
    $p = Join-Path "$srcRoot\bin" $d
    if (Test-Path $p) { Copy-Item $p (Join-Path "$stage\bin" $d) -Recurse }
}

# Compress payload.zip
Add-Type -AssemblyName System.IO.Compression.FileSystem
[System.IO.Compression.ZipFile]::CreateFromDirectory($stage, $zipPath, [System.IO.Compression.CompressionLevel]::Optimal, $false)

# 4. Assemble single-file Kestrel-Setup.exe: [stub] + [payload.zip] + [offset:i64] + [length:i64] + ["KSTLZIP1"]
$stubBytes = [System.IO.File]::ReadAllBytes($stub)
$zipInfo = Get-Item $zipPath
$offset = [int64]$stubBytes.Length
$length = [int64]$zipInfo.Length
$magic = [System.Text.Encoding]::ASCII.GetBytes('KSTLZIP1')

$outStream = [System.IO.File]::Open($outExe, [System.IO.FileMode]::Create, [System.IO.FileAccess]::Write)
try {
    $outStream.Write($stubBytes, 0, $stubBytes.Length)
    $zipStream = [System.IO.File]::OpenRead($zipPath)
    try {
        $zipStream.CopyTo($outStream)
    } finally {
        $zipStream.Dispose()
    }
    $offBytes = [System.BitConverter]::GetBytes($offset)
    $lenBytes = [System.BitConverter]::GetBytes($length)
    $outStream.Write($offBytes, 0, 8)
    $outStream.Write($lenBytes, 0, 8)
    $outStream.Write($magic, 0, 8)
} finally {
    $outStream.Dispose()
}

Remove-Item $stage -Recurse -Force
Remove-Item $zipPath -Force
$final = Get-Item $outExe
Write-Output ("Built: {0} ({1:N1} MB)" -f $final.FullName, ($final.Length / 1MB))
