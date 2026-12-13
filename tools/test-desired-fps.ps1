param([string]$Launcher="$PSScriptRoot/../launcher/out/Kestrel Launcher.exe")
$ErrorActionPreference='Stop'
Add-Type -AssemblyName PresentationFramework
$asm=[Reflection.Assembly]::LoadFrom((Resolve-Path $Launcher).Path)
$type=$asm.GetType('GameLauncher.LauncherWindow',$true)
$flags=[Reflection.BindingFlags]'Instance,NonPublic,DeclaredOnly'
$tab=$type.GetMethod('TabKeys',[Reflection.BindingFlags]'Static,NonPublic').Invoke($null,@('display'))
if($tab.IndexOf('desired_fps') -ne $tab.IndexOf('fps')+1){throw 'Controls not adjacent'}
$w=$type.GetConstructor($flags,$null,[type[]]@([bool]),$null).Invoke(@($true))
$temp=New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))
try{
 $type.GetField('_appDir',$flags).SetValue($w,$temp.FullName)
 $type.GetField('_settingsIni',$flags).SetValue($w,(Join-Path $temp.FullName 'launcher-settings.ini'))
 $settings=$type.GetField('_s',$flags).GetValue($w)
 $settings['fps']='off'
 $path=Join-Path $temp.FullName 'data\7952987A\settings.ini'
 $null=New-Item -ItemType Directory -Path (Split-Path $path)
 Set-Content $path @('[untested]','desired_fps = 60','reflection_quality = low')
 $type.GetMethod('SyncGameGraphics',$flags).Invoke($w,@())
 if($settings['desired_fps'] -ne '60'){throw 'Failed import'}
 foreach($value in '30','40','60','In-game (F10)'){
  $settings['desired_fps']=$value
  $type.GetMethod('OnChanged',$flags).Invoke($w,@('desired_fps'))
  $expected=if($value -eq 'In-game (F10)'){'default'}else{$value}
  $contents=Get-Content $path
  if($contents -notcontains "desired_fps = $expected" -or $contents -notcontains 'reflection_quality = low'){throw "INI write $value"}
  $settings['desired_fps']='stale'
  $type.GetMethod('SyncGameGraphics',$flags).Invoke($w,@())
  if($settings['desired_fps'] -ne $value -or $settings['fps'] -ne 'off'){throw "Read back $value"}
 }
 'Desired FPS import, all four choices, cap independence and graphics preservation passed'
}finally{Remove-Item -LiteralPath $temp.FullName -Recurse}
