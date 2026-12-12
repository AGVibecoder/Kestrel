"""Material effect hashes -> effect names.

    python -I effect_names.py <work dir>

A model material stores its effect as the joaat of the effect's name (`Shader` in the matdump manifest).
The names are NUL-terminated strings in shaders.rpf, each after its length byte; hashing every such string
and keeping the ones the materials use names them. Writes <work>/esle/effect-names.json {hash hex: name}.
"""
import json, mmap, os, re, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import game_file, joaat
work = sys.argv[1]
want = set()
for m in json.load(open(os.path.join(work, 'models/levels/models/manifest.json')))['Items']:
    for x in m.get('Materials') or ():
        want.add(x['Shader'].lower())
f = open(game_file('shaders.rpf'), 'rb'); m = mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ)
names = {}
for mt in re.finditer(rb'([\x03-\x50])([A-Za-z][A-Za-z0-9_]{1,78})\x00', m):
    if mt.group(1)[0] != len(mt.group(2)) + 1: continue
    h = f'{joaat(mt.group(2).decode()):08x}'
    if h in want: names.setdefault(h, mt.group(2).decode())
os.makedirs(os.path.join(work, 'esle'), exist_ok=True)
json.dump(names, open(os.path.join(work, 'esle/effect-names.json'), 'w'), indent=0)
print(f'material effects {len(want)}, named {len(names)}')
