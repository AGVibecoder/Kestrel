param([string]$Sample)
$ErrorActionPreference='Stop'
$asm=[Reflection.Assembly]::LoadFile((Resolve-Path "$PSScriptRoot/../launcher/out/Kestrel Launcher.exe").Path)
$probe=$asm.GetType('GameLauncher.LauncherWindow',$true).GetMethod('ProxyConflict',[Reflection.BindingFlags]'Static,NonPublic')
$dir=New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))
try {
 if ($probe.Invoke($null,@($dir.FullName))) {throw 'Clean install blocked'}
 if ($Sample) {
  $file=Join-Path $dir.FullName 'winhttp.dll'
  Copy-Item -LiteralPath $Sample -Destination $file
  if (!$probe.Invoke($null,@($dir.FullName))) {throw 'Missed OptiScaler'}
  Remove-Item -LiteralPath $file
  if ($probe.Invoke($null,@($dir.FullName))) {throw 'Conflict persisted'}
 }
 'Proxy tests passed'
} finally { Remove-Item -LiteralPath $dir.FullName -Recurse }
