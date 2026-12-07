param([string]$Version = '1.0.0.0')
$l='D:\vilauncher\repos\kestrel-devbuild\launcher'; $wpf='C:\Windows\Microsoft.NET\Framework64\v4.0.30319\WPF'; $fw='C:\Windows\Microsoft.NET\Framework64\v4.0.30319'
$refs=@("/r:$wpf\PresentationFramework.dll","/r:$wpf\PresentationCore.dll","/r:$wpf\WindowsBase.dll","/r:$fw\System.Xaml.dll","/r:$fw\System.Windows.Forms.dll","/r:$fw\System.dll","/r:$fw\System.Core.dll")
Set-Location $l
New-Item -ItemType Directory -Force out | Out-Null
# The file details Explorer shows.
@"
using System.Reflection;
[assembly: AssemblyTitle("Kestrel Launcher")]
[assembly: AssemblyProduct("Kestrel Devbuild")]
[assembly: AssemblyCompany("AGVibecoder")]
[assembly: AssemblyCopyright("GPL-3.0-or-later")]
[assembly: AssemblyVersion("$Version")]
[assembly: AssemblyFileVersion("$Version")]
"@ | Set-Content out\AssemblyInfo.cs -Encoding UTF8
& "$fw\csc.exe" /nologo /target:winexe /platform:x64 /win32icon:launcher.ico /resource:logo.png,logo.png /out:"out\Kestrel Launcher.exe" $refs Launcher.cs out\AssemblyInfo.cs
"launcher build exit $LASTEXITCODE"
exit $LASTEXITCODE
