param([string]$Version = '1.0.0.0')
$l=$PSScriptRoot; $wpf='C:\Windows\Microsoft.NET\Framework64\v4.0.30319\WPF'; $fw='C:\Windows\Microsoft.NET\Framework64\v4.0.30319'
$refs=@("/r:$wpf\PresentationFramework.dll","/r:$wpf\PresentationCore.dll","/r:$wpf\WindowsBase.dll","/r:$fw\System.Xaml.dll","/r:$fw\System.Windows.Forms.dll","/r:$fw\System.dll","/r:$fw\System.Core.dll")
$refs += @("/r:$fw\System.IO.Compression.dll","/r:$fw\Microsoft.CSharp.dll","/r:$fw\System.Web.Extensions.dll","/resource:amd-library.txt,amd-library.txt")
Set-Location $l
$tables = Get-ChildItem -File ..\tools\atlas\tables -ErrorAction Stop
$refs += @($tables | ForEach-Object { "/resource:$($_.FullName),atlas-table.$($_.Name)" })
New-Item -ItemType Directory -Force out | Out-Null
$ErrorActionPreference = "Stop"
& "$l/restore-player.ps1"
$refs += @("/r:out/Microsoft.Web.WebView2.Core.dll","/r:out/Microsoft.Web.WebView2.Wpf.dll")
# The file details Explorer shows.
@"
using System.Reflection;
[assembly: AssemblyTitle("Kestrel Launcher")]
[assembly: AssemblyProduct("Kestrel")]
[assembly: AssemblyCompany("AGVibecoder")]
[assembly: AssemblyCopyright("GPL-3.0-or-later")]
[assembly: AssemblyVersion("$Version")]
[assembly: AssemblyFileVersion("$Version")]
"@ | Set-Content out\AssemblyInfo.cs -Encoding UTF8
$refs += @(Get-ChildItem Scenes -File | ForEach-Object { "/resource:$($_.FullName),scene.$($_.Name)" })
& "$fw\csc.exe" /nologo /target:winexe /platform:x64 /win32icon:launcher.ico /resource:logo.png,logo.png /out:"out\Kestrel Launcher.exe" $refs Launcher.cs BuildLibrary.cs BuildUpdates.cs Coast.cs Radio.cs StartupArt.cs BuildRecycle.cs out\AssemblyInfo.cs
"launcher build exit $LASTEXITCODE"
exit $LASTEXITCODE


