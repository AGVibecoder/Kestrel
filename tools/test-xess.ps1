# Local SDK probe only. No installation, game launch or wrapper hooks.
param([Parameter(Mandatory)][string]$Runtime)
$ErrorActionPreference = 'Stop'
if (!(Test-Path -LiteralPath $Runtime -PathType Leaf)) { Write-Output 'Native fallback required (runtime absent)'; return }
$Runtime = (Get-Item -LiteralPath $Runtime).FullName
# https://github.com/intel/xess/tree/de0fb9c1c510661c571164e1418ceca8101dab69
$stream = [IO.File]::OpenRead($Runtime)
try {
if ((Get-FileHash -InputStream $stream).Hash -ne '251659DD84A3E84DE67C886A4186E01F3ECA49B00641906FE38BB6B807E5D5B7') { throw 'Unexpected XeSS runtime' }
if (![Environment]::Is64BitProcess) { throw 'Requires x64' }
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class IntelProbe {
 [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)] static extern IntPtr LoadLibraryExW(string path, IntPtr reserved, uint flags);
 [DllImport("kernel32.dll", ExactSpelling=true)] static extern IntPtr GetProcAddress(IntPtr lib,string name);
 [DllImport("kernel32.dll")] static extern bool FreeLibrary(IntPtr lib);
 [DllImport("d3d12.dll")] static extern int D3D12CreateDevice(IntPtr adapter,int level,ref Guid iid,out IntPtr dev);
 [StructLayout(LayoutKind.Sequential)] struct Size { public uint width,height; }
 [StructLayout(LayoutKind.Sequential)] struct Init {
 public Size output;
 public int quality,flags,creation,visible;
 public IntPtr buffer; public ulong bufferOffset;
 public IntPtr texture; public ulong textureOffset;
 public IntPtr library;
 }
 delegate int Create(IntPtr device,out IntPtr context);
 delegate int Query(IntPtr context,ref Size output,int quality,out Size input);
 delegate int Start(IntPtr context,ref Init init);
 delegate int Destroy(IntPtr context);
 static Delegate Bind(IntPtr lib,string name, Type t) {
 return Marshal.GetDelegateForFunctionPointer(GetProcAddress(lib,name),t);
 }
 static void Check(int result,string stage) {
 if(result<0) throw new Exception(stage+" returned "+result+". Native fallback required.");
 }
 public static void Run(string path) {
 if(Marshal.SizeOf(typeof(Init))!=64) throw new Exception("ABI");
 IntPtr lib=LoadLibraryExW(path,IntPtr.Zero,0x800);
 if(lib==IntPtr.Zero) throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
 IntPtr device=IntPtr.Zero,ctx=IntPtr.Zero;
 try {
 var create=(Create)Bind(lib,"xessD3D12CreateContext",typeof(Create));
 var query=(Query)Bind(lib,"xessGetInputResolution",typeof(Query));
 var start=(Start)Bind(lib,"xessD3D12Init",typeof(Start));
 var destroy=(Destroy)Bind(lib,"xessDestroyContext",typeof(Destroy));
 Guid id=new Guid("189819f1-1db6-4b57-be54-1821339b85f7");
 Marshal.ThrowExceptionForHR(D3D12CreateDevice(IntPtr.Zero,0xc000,ref id,out device));
 Check(create(device,out ctx),"Create");
 try {
 var init=new Init{output=new Size{width=2560,height=1440}, quality=103, flags=256};
 Size input;
 Check(query(ctx,ref init.output,init.quality,out input),"Resolution");
 if(input.width==0||input.height==0||input.width>init.output.width||input.height>init.output.height) throw new Exception("Invalid dimensions");
 Check(start(ctx,ref init),"Init");
 Console.WriteLine("XeSS Quality {0}x{1} -> 2560x1440 initialized",input.width,input.height);
 } finally { Check(destroy(ctx),"Destroy"); }
 } finally { if(device!=IntPtr.Zero) Marshal.Release(device); FreeLibrary(lib); }
 }
}
'@
[IntelProbe]::Run($Runtime)
} finally { $stream.Dispose() }
