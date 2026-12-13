$ErrorActionPreference = 'Stop'
$asm = [Reflection.Assembly]::LoadFile((Resolve-Path "$PSScriptRoot/../launcher/out/Kestrel Launcher.exe").Path)
$window = $asm.GetType('GameLauncher.LauncherWindow',$true)
$configure = $window.GetMethod('ConfigureHdr',[Reflection.BindingFlags]'Static,NonPublic')
$vars = New-Object System.Collections.Specialized.StringDictionary
$vars['DARNER_HDR']='1'
$configure.Invoke($null,@($vars.psobject.BaseObject,$true,'200','800'))
if ($vars['LARP_HDR'] -ne '1' -or $vars['LARP_HDR_PAPER_WHITE'] -ne '200' -or $vars['LARP_HDR_MAX_NITS'] -ne '800') { throw 'HDR values' }
$configure.Invoke($null,@($vars.psobject.BaseObject,$true,'150','auto'))
if ($vars.ContainsKey('LARP_HDR_MAX_NITS') -or $vars['LARP_HDR_PAPER_WHITE'] -ne '150') { throw 'Auto' }
$configure.Invoke($null,@($vars.psobject.BaseObject,$true,'501','NaN'))
if ($vars.Count -ne 1) { throw 'Invalid values' }
$configure.Invoke($null,@($vars.psobject.BaseObject,$false,'200','800'))
if ($vars.Count) { throw 'HDR off inherited old overrides' }
Write-Output 'Four HDR launch cases passed'
