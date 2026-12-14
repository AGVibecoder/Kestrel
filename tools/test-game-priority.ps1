param([string]$Launcher="$PSScriptRoot/../launcher/out/Kestrel Launcher.exe")
$ErrorActionPreference='Stop'
Add-Type -AssemblyName PresentationFramework
$a=[Reflection.Assembly]::LoadFrom((Resolve-Path $Launcher).Path)
$m=$a.GetType('GameLauncher.LauncherWindow',$true).GetMethod('SetGamePriority',[Reflection.BindingFlags]'Static,NonPublic')
$parent=[Diagnostics.Process]::GetCurrentProcess()
$before=$parent.PriorityClass
$child=Start-Process -FilePath "$PSHOME/powershell.exe" -ArgumentList '-NoProfile -Command Start-Sleep -Seconds 3' -PassThru -WindowStyle Hidden
try {
 $result=$m.Invoke($null,[object[]]@($child.PSObject.BaseObject))
 $child.Refresh()
 if($child.PriorityClass -ne 'High' -or $result -ne 'Kestrel game priority = High'){throw $result}
 $parent.Refresh()
 if($parent.PriorityClass -ne $before){throw 'Parent priority changed'}
 $child.WaitForExit()
 $fallback=$m.Invoke($null,[object[]]@($child.PSObject.BaseObject))
 if($fallback -notlike 'Kestrel could not confirm*'){throw 'Missing exit fallback'}
 'PASS High priority on child, parent unchanged, exited child handled'
}finally{$child.Dispose()}
