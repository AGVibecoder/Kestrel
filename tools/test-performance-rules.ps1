$ErrorActionPreference='Stop'
$asm=[Reflection.Assembly]::LoadFile((Resolve-Path "$PSScriptRoot/../launcher/out/Kestrel Launcher.exe").Path)
$type=$asm.GetType('GameLauncher.PerformanceRules',$true)
$resolve=$type.GetMethod('Resolve',[Reflection.BindingFlags]'Static,NonPublic')
$prep=$type.GetMethod('Prepare',[Reflection.BindingFlags]'Static,NonPublic')
$d=New-Object 'System.Collections.Generic.Dictionary[string,string]'
function Test-Choice($key,$value,$expected){
 $d[$key]=$value
 $null=$resolve.Invoke($null,@($d.psobject.BaseObject,$key))
 foreach($k in $expected.Keys){if($d[$k] -ne $expected[$k]){throw "$key => $k $($d[$k])"}}
}
Test-Choice chunks 1 @{pipeline_mode='default';chunks_release='1'}
Test-Choice chunks_atlas only @{chunks='1'}
Test-Choice pipeline_mode compile-all @{chunks='0';chunks_release='0';chunks_atlas='0'}
Test-Choice chunks_active 1 @{pipeline_mode='compile-all';chunks='0'}
Test-Choice chunks_atlas 1 @{pipeline_mode='default';chunks='1'}
Test-Choice chunks 0 @{chunks_atlas='0';chunks_release='0'}
Test-Choice chunks_release 1 @{chunks='1'}
Test-Choice compute_chain 1 @{}
Test-Choice compute_chain_tex 1 @{compute_chain='0'}
Test-Choice compute_chain 1 @{compute_chain_tex='0'}
Test-Choice barrier_coalesce 1 @{}
Test-Choice sync_after_compute 1 @{barrier_coalesce='0'}
Test-Choice barrier_coalesce 1 @{sync_after_compute='0'}
$e=New-Object System.Collections.Specialized.StringDictionary
foreach($k in 'PIPELINE_KEEP_ALL','CHUNKS','CHUNKS_RELEASE','CHUNKS_ATLAS','SYNC_AFTER_COMPUTE','BARRIER_COALESCE','COMPUTE_CHAIN','COMPUTE_CHAIN_TEX'){$e["LARP_$k"]='1'}
$null=$prep.Invoke($null,@($e.psobject.BaseObject,$false))
foreach($k in 'CHUNKS','CHUNKS_RELEASE','CHUNKS_ATLAS','BARRIER_COALESCE','COMPUTE_CHAIN'){if($e["LARP_$k"] -ne '0'){throw $k}}

$d.Clear()
$null=$resolve.Invoke($null,@($d.psobject.BaseObject,$null))
if ($d['rt_narrow_barriers'] -eq '1' -or $d['rt_parallel_blas'] -eq '1') { throw 'Unexpected RT default' }
Test-Choice rt_parallel_blas 1 @{rt_narrow_barriers='1';rt_parallel_blas='1'}
Test-Choice rt_narrow_barriers 0 @{rt_narrow_barriers='0';rt_parallel_blas='0'}
Test-Choice rt_narrow_barriers 1 @{rt_parallel_blas='0'}
Test-Choice rt_parallel_blas 1 @{rt_narrow_barriers='1'}
Test-Choice rt_parallel_blas 0 @{rt_narrow_barriers='1'}
Test-Choice allow_rt 0 @{rt_parallel_blas='0';rt_narrow_barriers='0'}
Test-Choice rt_parallel_blas 1 @{allow_rt='1';rt_narrow_barriers='1'}
Test-Choice allow_rt 0 @{rt_parallel_blas='0';rt_narrow_barriers='0'}
Test-Choice tex_atlas 1 @{midlayer_budget='1'}
Test-Choice midlayer_budget 0 @{tex_atlas='auto'}
Test-Choice midlayer_budget 1 @{tex_atlas='auto'}
Test-Choice tex_atlas 0 @{midlayer_budget='1'}
foreach ($rt in '0','1') {
    foreach ($parallel in '0','1') {
        foreach ($narrow in '0','1') {
            $d.Clear()
            $d['allow_rt']=$rt
            $d['rt_parallel_blas']=$parallel
            $d['rt_narrow_barriers']=$narrow
            $null=$resolve.Invoke($null,@($d.psobject.BaseObject,$null))
            if (($d['rt_parallel_blas'] -eq '1') -ne ($rt -eq '1' -and $parallel -eq '1')) {throw 'Preset BLAS mismatch'}
            if (($d['rt_narrow_barriers'] -eq '1') -ne ($rt -eq '1' -and ($parallel -eq '1' -or $narrow -eq '1'))) {throw 'Preset barriers mismatch'}
            if ($resolve.Invoke($null,@($d.psobject.BaseObject,$null))) {throw 'Resolution is not idempotent'}
        }
    }
}
foreach ($preload in $true,$false) {
    $e.Clear()
    $e['LARP_RT_PARALLEL_BLAS']='1'
    $e['LARP_RT_NARROW_BARRIERS']='0'
    $e['LARP_ALIAS_SHARE']='1'
    $e['LARP_TEX_ATLAS']='1'
    $e['LARP_MIDLAYER_BUDGET']='0'
    $log=$prep.Invoke($null,@($e.psobject.BaseObject,$preload))
    if ($e['LARP_RT_NARROW_BARRIERS'] -ne '1' -or $e['LARP_ALIAS_SHARE'] -ne '0' -or $e['LARP_MIDLAYER_BUDGET'] -ne '1') {throw 'Inconsistent overrides'}
    if ($log -notmatch 'RT_NARROW_BARRIERS=1 RT_PARALLEL_BLAS=1 ALIAS_SHARE=0') {throw 'Effective flags missing'}
    $e['LARP_NO_RT']='1'
    $null=$prep.Invoke($null,@($e.psobject.BaseObject,$preload))
    if ($e['LARP_RT_PARALLEL_BLAS'] -ne '0' -or $e['LARP_RT_NARROW_BARRIERS'] -ne '0') {throw 'Disabled RT still has active flags'}
}
'Performance rule checks passed'

$configure=$type.GetMethod('Configure21',[Reflection.BindingFlags]'Static,NonPublic')
$names=@('KESTREL_RT_SITES','LARP_TEXTURE_AT_CACHE','LARP_COPY_MEMO','LARP_DESCRIPTOR_STRIPES')
foreach($mask in 0..15){
 $env21=New-Object System.Collections.Specialized.StringDictionary
 foreach($i in 0..3){$d[$names[$i].ToLowerInvariant()]=[string](($mask -shr $i) -band 1)}
 $getter=[Func[string,string]]{param($k) $d[$k]}
 $null=$configure.Invoke($null,@($env21.psobject.BaseObject,$getter))
 foreach($n in $names){if($env21[$n] -ne $d[$n.ToLowerInvariant()]){throw "2.1 switch $n mask $mask"}}
}
Write-Output 'All 16 RT and RC.7 combinations passed'

$d['hudless_fg']='1'
$d['no_frame_gen']='1'
$d['frame_generation']='off'
$null=$resolve.Invoke($null,@($d.psobject.BaseObject,$null))
if ($d['hudless_fg'] -ne '0') {throw 'Disabled frame generation retained the HUD pass'}
$window=$asm.GetType('GameLauncher.LauncherWindow',$true)
$wide=$window.GetMethod('Wide',[Reflection.BindingFlags]'Static,NonPublic')
$configure=$window.GetMethod('ConfigureAspect',[Reflection.BindingFlags]'Instance,NonPublic')
$uninitialized=[Runtime.Serialization.FormatterServices]::GetUninitializedObject($window)
$launch=New-Object System.Collections.Specialized.StringDictionary
foreach($size in '3440x1440','3840x1200','2560x1440','5120x1440','3840x2160','2560x1080','1920x1200','5120x2160','1920x1080'){
 $expected=$size -in '3440x1440','3840x1200','5120x1440','2560x1080','5120x2160'
 $launch['LARP_RESOLUTION']=$size
 $art=$configure.Invoke($uninitialized,@($launch.psobject.BaseObject,$size))
 if($art -ne $expected -or $launch['LARP_HOR_PLUS'] -ne [string][int]$expected){throw "Stale Hor+ or artwork for $size"}
 if($wide.Invoke($null,@($size)) -ne $expected){throw "Wrong aspect for $size"}
}
Write-Output 'HUD and automatic aspect checks passed'
