$ErrorActionPreference="Stop"
$asm=[Reflection.Assembly]::LoadFile((Resolve-Path "$PSScriptRoot/../launcher/out/Kestrel Launcher.exe").Path)
$t=$asm.GetType('GameLauncher.LauncherWindow',$true)
$fn=$t.GetMethod('ConfigureNative',[Reflection.BindingFlags]'Static,NonPublic')
foreach($case in @('off,1/1,1.0','game,2/3,0.6667','fsr,,0.5','dlss,,0.5')){
 $mode,$scale,$factor=$case.Split(',')
 $envs=New-Object System.Collections.Specialized.StringDictionary
 $envs['LARP_UPSCALER']=$mode
 $envs['LARP_UPSCALER_SCALE']='0.5'
 $envs['KESTREL_TITLE_SCALE']='old'
 $envs['KESTREL_TITLE_TAA']='old'
 $fn.Invoke($null,@($envs.psobject.BaseObject,$mode))
 if($envs.ContainsKey('KESTREL_TITLE_TAA') -or $envs['LARP_UPSCALER_SCALE'] -cne $factor){throw $case}
 if($scale){
  if($envs['LARP_UPSCALER'] -ne 'off' -or $envs['KESTREL_TITLE_SCALE'] -ne $scale -or $envs['LARP_FRAME_GENERATION'] -ne 'off' -or $envs['LARP_NO_FRAME_GEN'] -ne '1' -or $envs['LARP_NEURAL'] -ne 'off'){throw $case}
 }elseif($envs.ContainsKey('KESTREL_TITLE_SCALE') -or $envs['LARP_UPSCALER'] -ne $mode){throw $case}
}
'Four native and external path cases passed'
