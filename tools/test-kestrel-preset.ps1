param([string]$Launcher="$PSScriptRoot/../launcher/out/Kestrel Launcher.exe",[string]$CopiedProfile)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName PresentationFramework
$a=[Reflection.Assembly]::LoadFrom((Resolve-Path $Launcher).Path)
$type=$a.GetType('GameLauncher.LauncherWindow',$true)
$flags=[Reflection.BindingFlags]'Instance,NonPublic,DeclaredOnly'
$w=$type.GetConstructor($flags,$null,[type[]]@([bool]),$null).Invoke(@($true))
function Invoke-ProfileMethod($name){$type.GetMethod($name,$flags).Invoke($w,@())}
$dir=New-Item -ItemType Directory -Path (Join-Path (Join-Path $PSScriptRoot ../target) ([guid]::NewGuid().ToString()))
try{
 $files=@{_appDir='';_settingsIni='launcher-settings.ini';_gameDirTxt='game-dir.txt';_optionsIni='options.ini'}
 foreach($key in $files.Keys){$type.GetField($key,$flags).SetValue($w,[IO.Path]::Combine($dir.FullName,$files[$key]))}
 $s=$type.GetField('_s',$flags).GetValue($w)
 $s.Clear()
 $s['resolution']='3440x1440'
 $s['mouse_sens']='0.009'
 $s['game_dir']='Z:\Sample'

 foreach($native in $true,$false){
  $type.GetMethod('ApplyGameProfile',$flags).Invoke($w,@($native))
  $ini=Invoke-ProfileMethod ReadGameValues
  if(!$type.GetMethod('GameApplied',$flags).Invoke($w,@($native))){throw 'Preset mismatch'}
  if($native -and ($s['sharpening'] -ne '1' -or $ini['upscaler_sharpening'] -ne '1' -or $s['upscaler'] -ne 'optiscaler' -or $s['upscaler_mode'] -ne 'balanced' -or $ini['upscaler_mode'] -ne 'balanced' -or $ini['upscaler'] -ne 'fsr' -or $s['frame_generation'] -ne '3x' -or $s['frame_generator'] -ne 'mvfg' -or $s['hudless_fg'] -ne '1' -or $ini['frame_generation'] -ne '3x' -or $ini['frame_generator'] -ne 'mvfg')){throw 'Wrong Kestrel Preset values'}
  if($native){
   $render=[Collections.Specialized.StringDictionary]::new()
   $render['LARP_UPSCALER_SCALE']='1.0'
   $render['KESTREL_TITLE_SCALE']='1/1'
   $type.GetMethod('ConfigureRendering',$flags).Invoke($w,(,$render))
   if($render['KESTREL_SR'] -ne 'optiscaler' -or $render['LARP_UPSCALER'] -ne 'fsr' -or $render['LARP_UPSCALER_SCALE'] -ne '0.58' -or $render['KESTREL_XESS_QUALITY'] -ne '102' -or $render['LARP_FRAME_GENERATION'] -ne '3x' -or $render['LARP_FRAME_GENERATOR'] -ne 'mvfg' -or $render['LARP_FG_HUDLESS'] -ne '1' -or $render.ContainsKey('LARP_NO_FRAME_GEN') -or $render['KESTREL_TITLE_SCALE'] -eq '1/1'){throw 'Incorrect OptiScaler 3x launch environment'}
  }
  if(!$native -and ($s['sharpening'] -eq '1' -or $ini['upscaler_sharpening'] -ne 'default')){throw 'Game Default changed'}
  foreach($easy in $true,$false){
   $view=$type.GetMethod('PresetSwitcherBar',$flags).Invoke($w,@($easy))
   $markup=[Windows.Markup.XamlWriter]::Save($view)
   if(!$markup.Contains('Kestrel Preset')){throw 'Label missing'}
  }
 }
 'PASS Kestrel Preset and Game Default'
 foreach($mode in 'off','game','fsr','xess','optiscaler','dlss','dittosr'){
  foreach($choice in 'off','on'){
   $s['upscaler']=$mode
   $s['title_taa']=$choice
   $envs=[Collections.Specialized.StringDictionary]::new()
   $envs['KESTREL_TITLE_TAA']='old'
   $type.GetMethod('ConfigureRendering',$flags).Invoke($w,(,$envs))
   if($mode -in 'off','game' -and $choice -eq 'on'){
    if($envs['KESTREL_TITLE_TAA'] -ne '2'){throw "Missing TAA $mode"}
   }elseif($envs.ContainsKey('KESTREL_TITLE_TAA')){throw "Unexpected TAA $mode"}
   if($mode -eq 'off' -and $envs['KESTREL_TITLE_SCALE'] -ne '1/1'){throw 'Native scale changed'}
   if($mode -eq 'game' -and $envs['KESTREL_TITLE_SCALE'] -ne '2/3'){throw 'Game scale changed'}
  }
 }
 'PASS TAA on/off for seven render modes'

}finally{$w=$null}
