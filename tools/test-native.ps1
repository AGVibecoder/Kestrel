$ErrorActionPreference="Stop"
$asm=[Reflection.Assembly]::LoadFile((Resolve-Path "$PSScriptRoot/../launcher/out/Kestrel Launcher.exe").Path)
$t=$asm.GetType('GameLauncher.LauncherWindow',$true)
$fn=$t.GetMethod('ConfigureNative',[Reflection.BindingFlags]'Static,NonPublic')
foreach($case in @('off,off,1/1,0','off,taa,1/1,1','game,off,2/3,1','game,taa,2/3,1','fsr,off,,','dlss,taa,,')){
 $mode,$aa,$scale,$taa=$case.Split(',')
 $envs=New-Object System.Collections.Specialized.StringDictionary
 $envs['LARP_UPSCALER']=$mode
 $envs['LARP_UPSCALER_SCALE']='0.5'
 $envs['KESTREL_TITLE_SCALE']='old'
 $envs['KESTREL_TITLE_TAA']='old'
 $fn.Invoke($null,@($envs.psobject.BaseObject,$mode,$aa))
 if($scale){
  if($envs['LARP_UPSCALER'] -ne 'off' -or $envs['KESTREL_TITLE_SCALE'] -ne $scale -or $envs['KESTREL_TITLE_TAA'] -ne $taa -or $envs['LARP_NO_FRAME_GEN'] -ne '1' -or $envs.ContainsKey('LARP_UPSCALER_SCALE')){throw $case}
 }elseif($envs.ContainsKey('KESTREL_TITLE_SCALE') -or $envs.ContainsKey('KESTREL_TITLE_TAA') -or $envs['LARP_UPSCALER'] -ne $mode -or $envs['LARP_UPSCALER_SCALE'] -ne '0.5'){throw $case}
}
'Six native path cases passed'
