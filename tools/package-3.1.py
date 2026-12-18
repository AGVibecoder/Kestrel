"""Build the 3.1 installer from a clean 3.0 payload and a verified graphics stage."""
import argparse
from hashlib import sha256
from pathlib import Path
import runpy
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[1]
graphics = runpy.run_path(str(ROOT/'tools/package-local-graphics.py'))
OPT = {
    'winmm.dll': '593f4b38598ff0bfae6e907230a27052e8e39468b7bb75070de1b2ab33ada98b',
    'OptiScaler.ini': '6a6b5f56f7779222f9c2d335fe17c2dfdba91b7f151f639d52d82d1242f145a5',
    'OptiScaler/amd_fidelityfx_loader_dx12.dll': 'e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb',
    'OptiScaler/amd_fidelityfx_upscaler_dx12.dll': 'aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace',
}


def stage(base, addons, license_file, dest):
    if dest.exists():
        raise ValueError('Use a new empty staging path')
    binary = dest/'bin'
    opt = binary/'OptiScalerRuntime'
    opt.mkdir(parents=True)
    for name in ['D3D12','fsr','dlss','shader-replace']:
        for p in (base/'bin'/name).rglob('*'):
            if not p.is_file():
                continue
            if p.suffix.lower() not in {'.dll','.dxil','.interface','.views'}:
                raise ValueError(p)
            target = dest/p.relative_to(base)
            target.parent.mkdir(exist_ok=True,parents=True)
            shutil.copyfile(p,target)
    shutil.copytree(binary/'D3D12',opt/'D3D12')
    graphics['stage_shaders'](binary)
    for folder in (binary,opt):
        for name in ('msvcp140.dll','vcruntime140.dll','vcruntime140_1.dll'):
            shutil.copyfile(base/'bin'/name,folder/name)
        for name,key in [('libxess.dll','XESS'),('Intel-XeSS-LICENSE.txt','LICENSE')]:
            (folder/name).write_bytes(graphics['check']((addons/'bin'/name).read_bytes(),graphics[key],name))
        shutil.copyfile(ROOT/'target/release/larp.exe',folder/'kestrel.exe')
    for name,pin in OPT.items():
        src = addons/'bin/OptiScalerRuntime'/name
        (opt/name).parent.mkdir(exist_ok=True)
        (opt/name).write_bytes(graphics['check'](src.read_bytes(),pin,name))
    if b'GNU GENERAL PUBLIC LICENSE' not in license_file.read_bytes():
        raise ValueError('Missing OptiScaler license')
    shutil.copyfile(license_file,opt/'LICENSE.txt')
    for name in ['Kestrel Launcher.exe','Microsoft.Web.WebView2.Core.dll','Microsoft.Web.WebView2.Wpf.dll',
                 'WebView2Loader.dll','WebView2-NOTICE.txt','WebView2-LICENSE.txt','Player/index.html']:
        (dest/name).parent.mkdir(exist_ok=True)
        shutil.copyfile(ROOT/'launcher/out'/name,dest/name)
    for name in ('controls.example.ini','launcher.ico','LICENSE.txt','NOTICE.txt','CREDITS.md'):
        shutil.copyfile(base/name,dest/name)
    shutil.copyfile(ROOT/'docs/3.1.md',dest/'README.md')
    (dest/'.kestrel-version').write_text('v3.1.0\n')
    if 'v3.1.0'.encode('utf-16le') not in (dest/'Kestrel Launcher.exe').read_bytes():
        raise ValueError('Wrong launcher')
    if b'XeSS first dispatch succeeded' not in (binary/'kestrel.exe').read_bytes():
        raise ValueError('Wrong runtime')
    # Ship one copy of what OptiScalerRuntime shares with bin (about 165 MB);
    # the launcher hard-links them back from its shared.txt.
    count, saved = runpy.run_path(str(ROOT/'tools/share-optiscaler-files.py'))['share'](dest)
    print(f'{count} shared OptiScaler files left out ({saved / 1048576:.1f} MB)', flush=True)
    manifest = {}
    for p in dest.rglob('*'):
        if p.is_file():
            name = p.relative_to(dest).as_posix()
            if any(k in name.lower() for k in ['dlssnr','dlss5nr','settings.ini','.log','cache','benchmark']):
                raise ValueError(name)
            manifest[name] = sha256(p.read_bytes()).hexdigest()
    (dest.parent/'payload.sha256').write_text(''.join(f'{v}  {k}\n' for k,v in sorted(manifest.items())))
    print('Verified',len(manifest),'public files',flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('base','addons','license','dest','iscc','output'):
        parser.add_argument(name,type=Path)
    a = parser.parse_args()
    stage(a.base,a.addons,a.license,a.dest)
    a.output.mkdir(exist_ok=True,parents=True)
    subprocess.run([a.iscc,'/Q',f'/DStage={a.dest.resolve()}','/DTag=v3.1.0','/DNumVersion=3.1.0.0',
                    f'/DOutDir={a.output.resolve()}','/DOutName=Kestrel-Setup',ROOT/'tools/kestrel-setup.iss'],check=True)
