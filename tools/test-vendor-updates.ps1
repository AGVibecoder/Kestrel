param([string]$RealZip,[string]$Launcher="$PSScriptRoot/../launcher/out/Kestrel Launcher.exe")
$ErrorActionPreference='Stop'
Add-Type -AssemblyName PresentationFramework
Add-Type -AssemblyName System.IO.Compression.FileSystem
$asm=[Reflection.Assembly]::LoadFrom((Resolve-Path $Launcher).Path)
$lib=$asm.GetType('GameLauncher.RuntimeLibrary',$true)
$src=$asm.GetType('GameLauncher.BuildSource',$true)
$vendor=$src::Catalog()|Where-Object Name -eq larpcity
$vendor.Version="v1.3.2-amd"
$test=Join-Path $PSScriptRoot ("../target/update-tests-"+[guid]::NewGuid().ToString("N"))
$test=[IO.Path]::GetFullPath($test)
$app=Join-Path $test 'App'
$package=Join-Path $test 'package'
$external=Join-Path $test 'External'
$null=New-Item -ItemType Directory "$package/bin",$app -Force
Copy-Item "$env:windir/System32/where.exe" "$package/bin/larp.exe"
Copy-Item "$env:windir/System32/where.exe" "$package/Launch Larp.exe"
Set-Content "$package/options.ini" "frame_rate = 60" -Encoding ASCII
Set-Content "$package/.source" "forged" -Encoding ASCII
Set-Content "$package/.link" "forged" -Encoding ASCII
Set-Content "$package/BUILD.txt" "Shader Cache Impact: vs v1.3.1-amd: NONE" -Encoding ASCII
[IO.Compression.ZipFile]::CreateFromDirectory($package,"$test/test.zip")
$next=$lib::Import("$test\scratch","$test/test.zip","New",$vendor,"larp-1.3.2-amd.zip")
if($next.Vendor -ne $vendor.Url -or $next.Linked){throw 'Source metadata'}
$null=New-Item -ItemType Directory "$external/bin" -Force
Copy-Item "$env:windir/System32/whoami.exe" "$external/bin/larp.exe"
$linked=$lib::Link($app,$external,$vendor,"v1.3.1-amd")
$vendor.Version='v1.3.1-amd'
$import=$lib::Import($app,"$test/test.zip","Old",$vendor,'larp-1.3.1-amd.zip')
if($lib::HasLauncher($linked)){throw 'Nested runtime detected as launcher'}
if([IO.Path]::GetFileName($lib::Original($import)) -ne 'Launch Larp.exe'){throw 'Imported launcher missing'}
Copy-Item "$env:windir/System32/where.exe" "$external/Run Me.exe"
Copy-Item "$env:windir/System32/where.exe" "$external/Helper.exe"
if($lib::HasLauncher($linked)){throw 'Ambiguous launcher'}
Rename-Item "$external/Helper.exe" 'Helper.disabled'
if([IO.Path]::GetFileName($lib::Original($linked)) -ne 'Run Me.exe'){throw 'Linked launcher missing'}
Copy-Item "$env:windir/System32/whoami.exe" "$external/Run Me.exe" -Force
$blocked=$false
try{$null=$lib::Original($linked)}catch{$blocked=$true}
if(!$blocked){throw 'Changed launcher accepted'}
if(@($lib::All($app)).Count -ne 2){throw 'List'}
foreach($b in $linked,$import){
 $r=$b.Root
 $null=New-Item -ItemType Directory "$r/data/7952987A/saves","$r/cache" -Force
 Set-Content "$r/data/7952987A/saves/save" "slot1"
 Set-Content "$r/cache/cache" "bytes"
 Set-Content "$r/options.ini" "frame_rate = 40"
 Set-Content "$r/game-dir.txt" 'Z:\games'
 Set-Content "$r/controls.ini" 'test'
 $f=[IO.File]::OpenRead($b.Exe)
 $blocked=$false
 try{$null=$lib::Activate($app,$b,$next)}catch{$blocked=$true}finally{$f.Dispose()}
 if(!$blocked -or !(Test-Path $b.Exe)){throw 'Busy file'}
 $new=$lib::Activate($app,$b,$next)
 if($new.Tag -ne 'v1.3.2-amd' -or $new.Root -ne $r -or $new.Id -ne $b.Id -or $new.Linked -ne $b.Linked){throw 'Activation'}
 if((Get-Content "$r/data/7952987A/saves/save") -ne 'slot1' -or (Get-Content "$r/options.ini") -ne 'frame_rate = 40' -or !(Test-Path "$r/controls.ini") -or !(Test-Path "$r/cache/cache")){throw 'Migration'}
 $old=$lib::Activate($app,$new,$null)
 if($old.Tag -ne 'v1.3.1-amd' -or $old.Hash -ne $b.Hash){throw 'Rollback'}
}
$lib::Unlink($app,$linked)
if(!(Test-Path $linked.Exe) -or @($lib::All($app)).Count -ne 1){throw 'Unlink'}
if(!$lib::Newer('v1.3.9-amd','v1.3.10-amd') -or $lib::Newer('v1.3.10','v1.3.9') -or $lib::Newer('v1.3.10','v1.3.11-rc.2')){throw 'Ordering'}
'PASS linked and managed installs, archive metadata, busy guard, migration, rollback, unlink and version ordering'

$release=[Activator]::CreateInstance($asm.GetType('GameLauncher.ReleaseInfo'))
$release.tag_name='v1.3.2-amd'
$asset=[Activator]::CreateInstance($asm.GetType('GameLauncher.ReleaseAsset'))
$asset.size=100
$asset.name='larp-1.3.2-amd.zip'
$asset.browser_download_url=$vendor.Url.TrimEnd('/')+'/releases/download/v1.3.2-amd/'+$asset.name
$release.assets=@($asset)
if(!$lib::MatchAsset($import,$vendor,$release)){throw 'Matching full zip'}
$asset.name='larp-1.3.2-amd-UPDATE.zip'
if($lib::MatchAsset($import,$vendor,$release)){throw 'Patch ZIP was accepted'}
$asset.name='larp-1.3.2-amd.zip'
$asset.browser_download_url='https://invalid.invalid/unknown.zip'
if($lib::MatchAsset($import,$vendor,$release)){throw 'Foreign asset origin'}
$type=$asm.GetType('GameLauncher.LauncherWindow')
$flags=[Reflection.BindingFlags]'Instance,NonPublic,DeclaredOnly'
$w=$type.GetConstructor($flags,$null,[type[]]@([bool]),$null).Invoke(@($true))
$type.GetField('_appDir',$flags).SetValue($w,$app)
$ui=$type.GetMethod('BuildLibraryPage',$flags).Invoke($w,@())
$ui.Measure([Windows.Size]::new(944,534))
$ui.Arrange([Windows.Rect]::new(0,0,944,534))
$ui.UpdateLayout()
if($ui.DesiredSize.Width -gt 944){throw 'Build library too wide'}
$xaml=[Windows.Markup.XamlWriter]::Save($ui)
foreach($label in 'Open original launcher','Create shortcut','Check &amp; update','Link folder','Update all','Roll back'){
 if(!$xaml.Contains($label)){throw "Missing $label"}
}
'PASS matching release, patch rejection, host rejection and library controls'
if($RealZip){
 $vendor.Version='v1.3.1-amd'
 $real=$lib::Import((Join-Path $test 'Real'),$RealZip,'LarpCity', $vendor,[IO.Path]::GetFileName($RealZip))
 $lib::Verify($real)
 if($real.Hash -ne 'A50D13ED91163236030E2C72CCB65831ED09431790933973930877D6AFB95B96'){throw 'Release hash'}
 'PASS LarpCity AMD FULL runtime hash'
}

$local=[IO.Path]::GetFullPath("$PSScriptRoot/../../Kestrel-3.2-local")
if(Test-Path "$local/Imported Builds/Sousa-LARP-AMD-v1-3-2-rc-1-*"){
 $sousa=$lib::All($local) | Where-Object Id -like 'Sousa-LARP-AMD-v1-3-2-rc-1-*' | Select-Object -First 1
 if([IO.Path]::GetFileName($lib::Original($sousa)) -ne 'Launch Larp.exe'){throw 'Sousa launcher missing'}
 'PASS existing Sousa install launcher detection'
}
