$ErrorActionPreference = 'Stop'
$pkg = Join-Path $PSScriptRoot 'out/webview2.zip'
$hash = '5EA526BBD728ADDA0DA4D31219267E96460494A427E4894C4E09D9F320F4B9AA'
if (!(Test-Path $pkg) -or (Get-FileHash $pkg).Hash -ne $hash) {
    Invoke-WebRequest -UseBasicParsing 'https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/1.0.3537.50/microsoft.web.webview2.1.0.3537.50.nupkg' -OutFile $pkg
}
if ((Get-FileHash $pkg).Hash -ne $hash) { throw 'WebView2 SDK checksum mismatch' }
$dir = Join-Path $PSScriptRoot 'out/sdk'
Expand-Archive -LiteralPath $pkg -DestinationPath $dir -Force
foreach ($dll in 'Microsoft.Web.WebView2.Core.dll','Microsoft.Web.WebView2.Wpf.dll') {
    Copy-Item "$dir/lib/net462/$dll" "$PSScriptRoot/out/$dll" -Force
}
Copy-Item "$dir/runtimes/win-x64/native/WebView2Loader.dll" "$PSScriptRoot/out/" -Force
foreach ($name in 'LICENSE.txt','NOTICE.txt') {
    Copy-Item "$dir/$name" "$PSScriptRoot/out/WebView2-$name" -Force
}
Copy-Item "$PSScriptRoot/Player" "$PSScriptRoot/out/" -Recurse -Force
