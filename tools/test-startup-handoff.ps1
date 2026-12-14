param([string]$Launcher="$PSScriptRoot/../launcher/out/Kestrel Launcher.exe")
$ErrorActionPreference='Stop'
Add-Type -AssemblyName PresentationFramework
$a=[Reflection.Assembly]::LoadFrom((Resolve-Path $Launcher).Path)
$t=$a.GetType('GameLauncher.LauncherWindow',$true)
$art=$t.GetNestedType('StartupArt',[Reflection.BindingFlags]'NonPublic')
$flags=[Reflection.BindingFlags]'Instance,NonPublic,DeclaredOnly'
$w=$t.GetConstructor($flags,$null,[type[]]@([bool]),$null).Invoke(@($true))
function New-Art {
 $script:ended=0
 $script:view=[Activator]::CreateInstance($art,[object[]]@($false,[int]$PID))
 $script:view.add_Ended([Action]{$script:ended++})
}
function Field($name){$art.GetField($name,$flags).GetValue($view)}
function Pump {
 $frame=New-Object Windows.Threading.DispatcherFrame
 $null=$w.Dispatcher.BeginInvoke([Windows.Threading.DispatcherPriority]::Background,[Action]{$frame.Continue=$false})
 [Windows.Threading.Dispatcher]::PushFrame($frame)
}
New-Art
$view.Observe('kestrel preload: compiling 100 / 100')
if((Field '_ending') -or (Field '_revealAt') -lt 180){throw 'Preload released early'}
$view.Observe('the title gets its input')
if((Field '_revealAt') -ne 45){throw 'Prompt deadline'}
$view.Observe('kestrel startup: manual Player confirmation')
$view.Close()
if($ended -ne 1){throw 'Manual prompt covered or double cleanup'}
New-Art
$view.Observe('kestrel startup: confirming Player')
if((Field '_revealAt') -ne 120){throw 'World deadline'}
$view.Observe("pipelines: the title's render phases are built")
if((Field '_revealAt') -ne 45 -or (Field '_ending')){throw 'Wrong phase gate'}
$w.GetType().GetField('_loading',$flags).SetValue($w,$view)
$proc=[Diagnostics.Process]::GetCurrentProcess()
$t.GetField('_running',$flags).SetValue($w,$proc)
# A directory is not writable as a log file.
$t.GetField('_logFile',$flags).SetValue($w,$PSScriptRoot)
$append=$t.GetMethod('AppendLogLine',$flags)
$null=$append.Invoke($w,@([Diagnostics.Process]::GetCurrentProcess(),'kestrel startup: gameplay presented'))
Pump
if(Field '_ending'){throw 'Stale process dismissed overlay'}
$null=$append.Invoke($w,@($proc,'INFO kestrel startup: gameplay presented'))
Pump
if(!(Field '_ending')){throw 'Log failure swallowed gameplay'}
$view.Close()
New-Art
$art.GetField('_revealAt',$flags).SetValue($view,[double]0)
$timer=Field '_timer'
$timer.Start()
Start-Sleep -Milliseconds 300
Pump
if($ended -ne 1 -or $timer.IsEnabled){throw 'Fallback failed'}
'PASS preload, manual confirmation, phase deadlines, stale output, unwritable log, fallback cleanup'
