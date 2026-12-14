param([string]$Capture,[string]$PreviewProfile,[string]$Launcher="$PSScriptRoot/../launcher/out/Kestrel Launcher.exe")
$ErrorActionPreference='Stop'
Add-Type -AssemblyName PresentationFramework
$asm=[Reflection.Assembly]::LoadFrom((Resolve-Path $Launcher).Path)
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
$steps=2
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
  $scroll=Read-Control '_setupScroll'
  if(!$scroll -or $scroll.ViewportHeight -lt 200 -or $scroll.ScrollableWidth -gt 0){throw 'Setup clipped'}
  $cards=@($scroll.Content.Children | Where-Object { $_ -is [Windows.Controls.Border] -and
    [Windows.Markup.XamlWriter]::Save($_) -match 'Transfer savefiles from another build' })
  $markup=[Windows.Markup.XamlWriter]::Save($scroll.Content)
  foreach($label in 'Ultrawide HUD','Radar scale','Custom - towards edge','Custom - bottom margin'){
   if([regex]::Matches($markup,('Text="'+[regex]::Escape($label)+'"')).Count -ne 1){throw "Missing or duplicate $label in setup mode $i"}
  }
  if($cards.Count -ne 1){throw "Expected one transfer card in setup mode $i"}
  if($Capture -and !$show) {
    if($PreviewProfile){
      $settings['game_dir']=(Get-Content (Join-Path $PreviewProfile 'game-dir.txt') -First 1)
      $type.GetField('_appDir',$flags).SetValue($w,$PreviewProfile)
      $type.GetField('_appExe',$flags).SetValue($w,(Join-Path $PreviewProfile 'bin/kestrel.exe'))
      $type.GetField('_settingsIni',$flags).SetValue($w,(Join-Path $PreviewProfile 'launcher-settings.ini'))
      $type.GetMethod('LoadSettings',$flags).Invoke($w,@())
      $type.GetMethod('Redraw',$flags).Invoke($w,@())
    }
    $width=1180;$height=720
    Measure-Layout $width $height
    $bitmap=[Windows.Media.Imaging.RenderTargetBitmap]::new($width,$height,96,96,[Windows.Media.PixelFormats]::Pbgra32)
    $bitmap.Render($w.Content)
    $png=[Windows.Media.Imaging.PngBitmapEncoder]::new()
    $png.Frames.Add([Windows.Media.Imaging.BitmapFrame]::Create($bitmap))
    $stream=[IO.File]::Create((Join-Path $Capture "setup-$i.png"))
    try{$png.Save($stream)}finally{$stream.Dispose()}
  }
 }
 $type.GetMethod('ChooseSetup',$flags).Invoke($w,@(0))
 $settings['upscaler']='fsr'
 $settings['upscaler_mode']='native'
 $original=$settings['resolution']
 foreach($res in '3840x2160','5120x2160'){
  $settings['resolution']=$res
  $prior=Read-Control '_setupScroll'
  $type.GetMethod('OnChanged',$flags).Invoke($w,@('resolution'))
  Measure-Layout (944+$side) 576
  if ($prior -eq (Read-Control '_setupScroll')){throw 'Resolution change did not refresh the setup'}
  $labels=(Read-Control '_setupScroll').Content.Children | ForEach-Object {[Windows.Markup.XamlWriter]::Save($_)}
  if(($labels -join '') -notmatch [regex]::Escape("Native ($res)")){throw "Stale render dimensions for $res"}
 }
 $settings['resolution']=$original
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
"7 settings tabs, $steps setup modes and 3 exit states passed with and without player"
