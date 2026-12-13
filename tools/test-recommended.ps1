param([string]$Launcher="$PSScriptRoot/../launcher/out/Kestrel Launcher.exe",[string]$CopiedProfile)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName PresentationFramework
$a=[Reflection.Assembly]::LoadFrom((Resolve-Path $Launcher).Path)
$type=$a.GetType('GameLauncher.LauncherWindow',$true)
$flags=[Reflection.BindingFlags]'Instance,NonPublic,DeclaredOnly'
$w=$type.GetConstructor($flags,$null,[type[]]@([bool]),$null).Invoke(@($true))
function Invoke-ProfileMethod($name){$type.GetMethod($name,$flags).Invoke($w,@())}
$dir=New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))
try{
 $files=@{_appDir='';_settingsIni='launcher-settings.ini';_gameDirTxt='game-dir.txt';_optionsIni='options.ini'}
 foreach($key in $files.Keys){$type.GetField($key,$flags).SetValue($w,[IO.Path]::Combine($dir.FullName,$files[$key]))}
 $s=$type.GetField('_s',$flags).GetValue($w)
 $s.Clear()
 $s['resolution']='3440x1440'
 $s['mouse_sens']='0.009'
 $s['game_dir']='Z:\Sample'
 Invoke-ProfileMethod InitializeRecommended
 $s.Clear()
 Invoke-ProfileMethod LoadSettings
 function Assert-Profile {
  if(!(Invoke-ProfileMethod RecommendedApplied)){throw 'Not recognized as Recommended'}
  $ini=Invoke-ProfileMethod ReadGameValues
  if($ini['desired_fps'] -ne '60' -or $ini['directional_shadow_quality'] -ne 'low' -or $ini['rt_dynamic_shadows'] -ne 'off' -or $ini['frame_generation'] -ne 'off' -or $ini['upscaler_mode'] -ne 'native'){throw 'Graphics values'}
  $envs=[Collections.Specialized.StringDictionary]::new()
  $type.GetMethod('ConfigureRendering',$flags).Invoke($w,(,$envs))
  if($envs['LARP_UPSCALER_SCALE'] -ne '1.0' -or $envs['LARP_FRAME_GENERATOR'] -or $envs['LARP_NO_FRAME_GEN'] -ne '1' -or $envs['LARP_FRAME_GENERATION'] -ne 'off' -or $envs['LARP_FG_HUDLESS'] -ne '0' -or $s['upscaler'] -ne 'fsr'){throw 'Rendering flags'}
 }
 Assert-Profile
 $s['desired_fps']='30'
 $s['diag_log']='1'
 $s['frame_generation']='2x'
 Invoke-ProfileMethod SaveSettings
 Invoke-ProfileMethod InitializeRecommended
 if((Invoke-ProfileMethod RecommendedApplied) -or $s['frame_generation'] -ne '2x'){throw 'Upgrade reset'}
 Invoke-ProfileMethod ApplyRecommended
 Assert-Profile
 if($s['resolution'] -ne '3440x1440' -or $s['mouse_sens'] -ne '0.009' -or $s['game_dir'] -ne 'Z:\Sample'){throw 'Personal settings changed'}
 'Fresh setup, upgrade preservation, reapply, personal settings and render flags passed'
 if($CopiedProfile){
  foreach($file in 'launcher-settings.ini','data\7952987A\settings.ini'){Copy-Item -LiteralPath (Join-Path $CopiedProfile $file) -Destination (Join-Path $dir.FullName $file) -Force}
  $s.Clear()
  Invoke-ProfileMethod LoadSettings
  $preset=$type.GetField('InitialSettings',[Reflection.BindingFlags]'Static,NonPublic').GetValue($null)
  foreach ($pair in $preset) {if ($s[$pair[0]] -ne $pair[1]) {Write-Host "Mismatch $($pair[0]) = $($s[$pair[0]]) instead of $($pair[1])"}}
  if(!(Invoke-ProfileMethod RecommendedApplied)){throw 'Transferred settings not recognized'}
  Invoke-ProfileMethod ApplyRecommended
  Assert-Profile
  'Transferred profile recognized'
 }
}finally{Remove-Item -LiteralPath $dir.FullName -Recurse }
