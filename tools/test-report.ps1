$ErrorActionPreference='Stop'
Add-Type -AssemblyName PresentationFramework
$asm=[Reflection.Assembly]::LoadFrom((Resolve-Path "$PSScriptRoot/../launcher/out/Kestrel Launcher.exe").Path)
$type=$asm.GetType('GameLauncher.LauncherWindow',$true)
$paint=$type.GetMethod('PaintReport',[Reflection.BindingFlags]'Static,NonPublic')
$b=[Windows.Controls.Button]::new()
foreach($fail in $false,$true,$true,$false){
 $paint.Invoke($null,@($b,$fail))
 if(($b.FontWeight -eq [Windows.FontWeights]::Bold) -ne $fail){throw 'Wrong report emphasis'}
 if($b.Foreground.Color -eq $b.Background.Color){throw 'Contrast'}
}
'Report appearance and reset passed'
