"""Build an isolated local installer from a clean Kestrel stage. No upload step."""
import argparse
from hashlib import sha256
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
PIN = '699310900fc3928aa1195886c474d86e4ddd6d49c5467cfaa60d019c1b63f05b'
XESS = '251659dd84a3e84de67c886a4186e01f3eca49b00641906fe38bb6b807e5d5b7'
LICENSE = '784be42c39a4a4d03cf85d88e15e59d75828fca773ce45b8dbfffbd7eaf208df'


def check(data, expected, name):
    if sha256(data).hexdigest() != expected:
        raise ValueError(f'Unexpected checksum for {name}')
    return data


def prepare(base, sdk, archive, dest):
    with archive.open('rb') as f:
        digest = sha256()
        for block in iter(lambda: f.read(1048576), b''):
            digest.update(block)
    if digest.hexdigest() != PIN:
        raise ValueError('Expected the reviewed RedDukeDev 1.4.1 archive')
    shutil.copytree(base, dest)
    shutil.copyfile(ROOT/'docs/graphics-local.md',dest/'GRAPHICS.md')
    binary = dest / 'bin'
    opt = binary / 'OptiScalerRuntime'
    opt.mkdir()
    for path in ('msvcp140.dll','vcruntime140.dll','vcruntime140_1.dll'):
        shutil.copyfile(binary / path, opt / path)
    shutil.copytree(binary / 'D3D12', opt / 'D3D12')
    for folder in (binary, opt):
        (folder / 'libxess.dll').write_bytes(check((sdk/'libxess.dll').read_bytes(), XESS, 'Intel XeSS'))
        (folder / 'Intel-XeSS-LICENSE.txt').write_bytes(check((sdk/'LICENSE.txt').read_bytes(), LICENSE, 'Intel license'))
    with zipfile.ZipFile(archive) as z:
        prefix = 'dlss5-nr-amd-custom/'
        (opt/'winmm.dll').write_bytes(z.read(prefix+'OptiScaler.dll'))
        ini = z.read(prefix+'OptiScaler.ini')
        for key in ('Dlss','Fsr2','Fsr3','Ffx','XeSS'):
            field = f'Enable{key}Inputs='.encode()
            if ini.count(field+b'auto') != 1:
                raise ValueError(field)
            ini = ini.replace(field+b'auto', field+(b'true' if key=='XeSS' else b'false'))
        (opt/'OptiScaler.ini').write_bytes(ini.replace(b'Dx12Upscaler=auto',b'Dx12Upscaler=xess'))
        for dll in ('amd_fidelityfx_loader_dx12.dll','amd_fidelityfx_upscaler_dx12.dll'):
            item = 'OptiScaler/'+dll
            (opt/item).parent.mkdir(exist_ok=True)
            (opt/item).write_bytes(z.read(prefix+item))
        for line in (ROOT/'docs/neural-1.4.1.sha256').read_text().splitlines():
            expected, path = line.split()
            rel = Path(path).relative_to('bin/dlss5nr')
            if '..' in rel.parts:
                raise ValueError(path)
            data = z.read(prefix+'OptiScaler/dlss5nr/'+rel.as_posix())
            (dest/path).parent.mkdir(exist_ok=True, parents=True)
            (dest/path).write_bytes(check(data,expected,path))
    (dest/'RUNTIME-NOTES.txt').write_text(
        'Private evaluation only. Do not redistribute.\nIntel XeSS SDK de0fb9c. See bin/Intel-XeSS-LICENSE.txt.\n'
        'OptiScaler https://github.com/optiscaler/OptiScaler via RedDukeDev 1.4.1.\n'
        'AMD neural runtime https://github.com/RedDukeDev/dlss5-nr-amd-custom/releases/tag/1.4.1\n'
        'See bin/dlss5nr/THIRD_PARTY.md and LICENSE. Neural rendering requires compatible AMD drivers.\n')


def stage_shaders(binary):
    source = binary / 'shader-replace'
    target = binary / 'OptiScalerRuntime' / 'shader-replace'
    def inventory(root):
        return {p.relative_to(root): sha256(p.read_bytes()).digest()
                for p in root.rglob('*') if p.is_file()}
    expected = inventory(source)
    if len(expected) < 164 or not any(p.suffix == '.dxil' for p in expected):
        raise ValueError('Missing or incomplete Kestrel replacement shader package')
    shutil.copytree(source, target, dirs_exist_ok=True)
    if inventory(target) != expected:
        raise ValueError('OptiScaler shader package differs from the main runtime')


def finish(dest, iscc, out):
    stage_shaders(dest/'bin')
    exe = ROOT/'target/release/larp.exe'
    launcher = ROOT/'launcher/out/Kestrel Launcher.exe'
    if not all(s in exe.read_bytes() for s in (b'XeSS first dispatch succeeded', b'kestrel pipeline audit begin')):
        raise ValueError('Rebuild the runtime first')
    if 'KESTREL_XESS_QUALITY'.encode('utf-16le') not in launcher.read_bytes():
        raise ValueError('Rebuild the launcher first')
    for folder in (dest/'bin',dest/'bin/OptiScalerRuntime'):
        shutil.copyfile(exe,folder/'kestrel.exe')
    shutil.copyfile(launcher,dest/launcher.name)
    (dest/'.kestrel-version').write_text('v3.0.0.1\n')
    out.mkdir(exist_ok=True, parents=True)
    subprocess.run([iscc,'/Q',f'/DStage={dest}','/DTag=v3.0.0.1','/DNumVersion=3.0.0.1',
                    f'/DOutDir={out}','/DOutName=Kestrel-Graphics-Local','/DLocalGraphics',
                    ROOT/'tools/kestrel-setup.iss'],check=True)


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    for name in ('base','sdk','archive','iscc','out'):
        p.add_argument(name,type=Path)
    args = p.parse_args()
    stage = Path(tempfile.mkdtemp(dir=args.base.parent,prefix='graphics-local-'))/'stage'
    print(stage,flush=True)
    prepare(args.base,args.sdk,args.archive,stage)
    finish(stage,args.iscc,args.out.resolve())
