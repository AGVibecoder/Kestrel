$ErrorActionPreference = 'Stop'
$asm = [Reflection.Assembly]::LoadFile((Resolve-Path "$PSScriptRoot/../launcher/out/Kestrel Launcher.exe").Path)
$window = $asm.GetType('GameLauncher.LauncherWindow',$true)
$configure = $window.GetMethod('ConfigureSuperResolution',[Reflection.BindingFlags]'Static,NonPublic')
$envMap = [System.Collections.Specialized.StringDictionary]::new()
$cases = @{'native'='106,1.0';'ultra quality'='104,0.77';'quality'='103,0.6667';'balanced'='102,0.58';'performance'='101,0.5';'ultra performance'='100,0.3333';'default'='103,0.6667'}
foreach ($pick in 'xess','optiscaler') {
    foreach ($pair in $cases.GetEnumerator()) {
        $configure.Invoke($null, @($envMap,$pick,$pair.Key))
        if ($envMap['KESTREL_SR'] -ne $pick -or $envMap['LARP_UPSCALER'] -ne 'fsr' -or
            ($envMap['KESTREL_XESS_QUALITY'] + ',' + $envMap['LARP_UPSCALER_SCALE']) -ne $pair.Value) {
            throw "Failed $pick $($pair.Key)"
        }
    }
    $configure.Invoke($null,@($envMap,'off','native'))
    if ($envMap.ContainsKey('KESTREL_SR') -or $envMap.ContainsKey('KESTREL_XESS_QUALITY')) {throw 'Leaked upscaler override'}
}
'14 quality mappings and two reset tests passed'
