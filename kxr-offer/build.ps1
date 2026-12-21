param([string]$OutDir=(Join-Path $PSScriptRoot 'dist'))
$ErrorActionPreference='Stop'
[void][IO.Directory]::CreateDirectory($OutDir)
$compiler=Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
& $compiler /nologo /target:winexe /platform:x64 /optimize+ /r:System.Windows.Forms.dll /r:System.Drawing.dll "/win32manifest:$PSScriptRoot\app.manifest" "/win32icon:$PSScriptRoot\launcher.ico" "/out:$OutDir\Kestrel-Setup.exe" "$PSScriptRoot\Offer.cs"
if ($LASTEXITCODE) {throw 'Build failed'}
