param([string]$Capture)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName PresentationFramework
$asm=[Reflection.Assembly]::LoadFrom((Resolve-Path "$PSScriptRoot/../launcher/out/Kestrel Launcher.exe").Path)
$type=$asm.GetType('GameLauncher.LauncherWindow',$true)
$flags=[Reflection.BindingFlags]'Instance,NonPublic,DeclaredOnly'
$w=$type.GetConstructor($flags,$null,[type[]]@([bool]),$null).Invoke(@($true))
function Read-Control($name){$type.GetField($name,$flags).GetValue($w)}
function Render-Page($page){
 $type.GetMethod('Show',$flags).Invoke($w,@($page))
}
function Measure-Layout($width,$height){
 $size=[Windows.Size]::new($width,$height)
 $w.Content.Measure($size)
 $w.Content.Arrange([Windows.Rect]::new($size))
 $w.Content.UpdateLayout()
 $type.GetMethod('ArrangeShell',$flags).Invoke($w,@())
 $w.Content.UpdateLayout()
 if((Read-Control '_content').ActualHeight -lt 500){throw 'Main content clipped'}
}
(Read-Control '_splash').Visibility='Collapsed'
$settings=Read-Control '_s'
$settings['game_dir']='Z:\'+('Long folder name\'*13)
$steps=$type.GetField('Steps',[Reflection.BindingFlags]'Static,NonPublic').GetValue($null).Length
foreach($show in $true,$false){
 (Read-Control '_radio').Parent.Visibility=if($show){'Visible'}else{'Collapsed'}
 $type.GetMethod('FitShell',$flags).Invoke($w,@($show))
 $side=384*[int]$show
 foreach($tab in 'game','display','graphics','performance','controls','dependencies','advanced'){
  $type.GetField('_settingsTab',$flags).SetValue($w,$tab)
  Render-Page 'settings'
  Measure-Layout (944+$side) 576
 }
 Render-Page 'setup'
 for($i=0;$i -lt $steps;$i++){
  $type.GetField('_setupStep',$flags).SetValue($w,$i)
  $type.GetMethod('Redraw',$flags).Invoke($w,@())
  Measure-Layout (944+$side) 576
 }
 Render-Page 'play'
 foreach($status in 'Game closed (code -1073741819)','Launch failed (-1)','Game closed (code 0)'){
  $failed=!$status.EndsWith('(code 0)')
  $type.GetMethod('LaunchStatus',$flags).Invoke($w,@($status,[Windows.Media.Brushes]::White,$failed))
  foreach($width in (944+$side),(1180+$side)){
   $height=if($width -eq 944+$side){576}else{720}
   Measure-Layout $width $height
   $b=Read-Control '_reportButton'
   $label=Read-Control '_status'
   $play=Read-Control '_playButton'
   if(($b.FontWeight -eq [Windows.FontWeights]::Bold) -ne $failed -or $label.Text -ne $status -or !$play.ActualWidth){throw 'Crash state'}
   if($label.TranslatePoint([Windows.Point]::new($label.ActualWidth,0),$b).X -gt 0){throw 'Report overlaps status'}
   if($Capture -and $status.Contains('-1073741819')){
    $bitmap=[Windows.Media.Imaging.RenderTargetBitmap]::new($width,$height,96,96,[Windows.Media.PixelFormats]::Pbgra32)
    $bitmap.Render($w.Content)
    $png=[Windows.Media.Imaging.PngBitmapEncoder]::new()
    $png.Frames.Add([Windows.Media.Imaging.BitmapFrame]::Create($bitmap))
    $stream=[IO.File]::Create((Join-Path $Capture "report-$width.png"))
    try{$png.Save($stream)}finally{$stream.Dispose()}
   }
  }
 }
}
"7 settings tabs, $steps setup steps and 3 exit states passed with and without player"
