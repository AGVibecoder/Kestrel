$ErrorActionPreference='Stop'
Add-Type -AssemblyName PresentationFramework
$asm=[Reflection.Assembly]::LoadFrom((Resolve-Path "$PSScriptRoot/../launcher/out/Kestrel Launcher.exe").Path)
$type=$asm.GetType('GameLauncher.LauncherWindow',$true)
$flags=[Reflection.BindingFlags]'Instance,NonPublic,DeclaredOnly'
$w=$type.GetConstructor($flags,$null,[type[]]@([bool]),$null).Invoke(@($true))
$count=0
$initial=$w.Width
$w.WindowState='Minimized'
$type.GetMethod('FitShell',$flags).Invoke($w,@($false))
$w.WindowState='Normal'
$type.GetMethod('FitShell',$flags).Invoke($w,@($true))
if($w.Width -ne $initial){throw 'Restore changed width'}
foreach($show in @($true,$false)){
 $type.GetField('_radio',$flags).GetValue($w).Parent.Visibility=if($show){'Visible'}else{'Collapsed'}
 $type.GetMethod('FitShell',$flags).Invoke($w,@($show))
 foreach($page in 'play','settings','builds','setup','tools'){
  $type.GetMethod('Show',$flags).Invoke($w,@($page))
  foreach($scale in 1,1.25,1.5){
   foreach($pixels in @('1024,600','1366,768','1920,1080','3440,1440')){
    $x,$y=$pixels.Split(',')
    $area=[Windows.Size]::new(([double]$x/$scale),([double]$y/$scale))
    $min=$type.GetMethod('MinimumShell',[Reflection.BindingFlags]'Static,NonPublic').Invoke($null,@($area,$show))
    if($min.Width -gt $area.Width -or $min.Height -gt $area.Height){throw 'Minimum too large'}
    foreach($size in @($min,$area)){
     $w.Content.Measure($size)
     $w.Content.Arrange([Windows.Rect]::new($size))
     $w.Content.UpdateLayout()
     $type.GetMethod('ArrangeShell',$flags).Invoke($w,@())
     $w.Content.UpdateLayout()
     $dock=$w.Content.Children[0].Content
     if($dock.ActualWidth -lt (820+384*[int]$show) -or $dock.ActualHeight -lt 504){throw "Clipped $page $size"}
     $count++
    }
   }
  }
 }
}
"$count layout checks passed"
