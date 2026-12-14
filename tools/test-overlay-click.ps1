param([string]$Launcher="$PSScriptRoot/../launcher/out/Kestrel Launcher.exe")
$ErrorActionPreference='Stop'
Add-Type -AssemblyName PresentationFramework
$a=[Reflection.Assembly]::LoadFrom((Resolve-Path $Launcher).Path)
$t=$a.GetType('GameLauncher.LauncherWindow',$true)
$f=[Reflection.BindingFlags]'Instance,NonPublic,DeclaredOnly'
function ReadField($name){$t.GetField($name,$f).GetValue($w)}
foreach($show in $true,$false){
$w=$t.GetConstructor($f,$null,[type[]]@([bool]),$null).Invoke(@($true))
(ReadField '_splash').Visibility='Collapsed'
(ReadField '_radio').Parent.Visibility=if($show){'Visible'}else{'Collapsed'}
$proc=[Diagnostics.Process]::GetCurrentProcess()
$t.GetField('_running',$f).SetValue($w,$proc)
$t.GetMethod('StartArtwork',$f).Invoke($w,@($proc,$false))
$art=ReadField '_loading'
if(!$art){throw 'No artwork'}
$shell=$w.Content; $w.Content=$null; $hostWindow=[Windows.Window]::new(); $hostWindow.ShowActivated=$false; $hostWindow.ShowInTaskbar=$false; $hostWindow.Left=-30000; $hostWindow.Top=-30000; $hostWindow.Content=$shell; $hostWindow.Show()
foreach($wide in 944,1920,3440){
$size=[Windows.Size]::new($wide,([math]::Min(1440,$wide*0.61)))
$shell.Measure($size)
$shell.Arrange([Windows.Rect]::new($size))
$shell.UpdateLayout()
$t.GetMethod('ArrangeShell',$f).Invoke($w,@())
$shell.UpdateLayout()
$actions=$art.GetType().GetField('Actions',$f).GetValue($art)
$skip=$actions.Children[0].Children[0]
$pt=$skip.TranslatePoint([Windows.Point]::new($skip.ActualWidth/2,$skip.ActualHeight/2),$shell)
$hit=$shell.InputHitTest($pt)
$node=$hit
while($node -and $node -ne $skip){$node=[Windows.Media.VisualTreeHelper]::GetParent($node)}
if(!$node){throw "Show game blocked by $($hit) at $pt with player $show"}
}
$hostWindow.Content=$null; $hostWindow.Close(); $w.Content=$shell; $skip.RaiseEvent([Windows.RoutedEventArgs]::new([Windows.Controls.Button]::ClickEvent))
if((ReadField '_loading') -or $w.Topmost -or $shell.Children.Contains($art) -or $shell.Children.Contains($actions) -or $w.WindowState -ne 'Minimized' -or $proc.HasExited){throw 'Dismiss failed'}
$af=$art.GetType()
$art.Observe('kestrel preload: compiling 72 / 100')
$deadline=$af.GetField('_revealAt',$f).GetValue($art)
foreach($cycle in 1,2){
 if((ReadField '_hiddenLoading') -ne $art){throw 'Missing suspended overlay'}
 $w.WindowState='Normal'
 $t.GetMethod('Show',$f).Invoke($w,@('play'))
 $button=ReadField '_playButton'
 if(!$button.IsEnabled -or $button.Child.Text -ne 'Show loading screen'){throw 'Missing restore button'}
 $click=[Windows.Input.MouseButtonEventArgs]::new([Windows.Input.Mouse]::PrimaryDevice,0,[Windows.Input.MouseButton]::Left)
 $click.RoutedEvent=[Windows.UIElement]::MouseLeftButtonUpEvent
 $button.RaiseEvent($click)
 if((ReadField '_loading') -ne $art -or (ReadField '_hiddenLoading') -or !$w.Topmost -or $actions.Children.Count -ne 2){throw 'Failed to reattach overlay'}
 if($af.GetField('_revealAt',$f).GetValue($art) -ne $deadline -or $af.GetField('_caption',$f).GetValue($art).Text -ne 'compiling 72 / 100'){throw 'Progress reset'}
 $skip.RaiseEvent([Windows.RoutedEventArgs]::new([Windows.Controls.Button]::ClickEvent))
}
$art.Observe('kestrel startup: gameplay presented')
if((ReadField '_hiddenLoading') -or $button.IsEnabled -or $button.Child.Text -ne 'RUNNING' -or $af.GetField('_timer',$f).GetValue($art).IsEnabled){throw 'Gameplay retained restore button'}
}
'PASS overlay hit testing, repeated reopen, progress, deadline and gameplay cleanup with and without radio'
