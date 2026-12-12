"""Atlas tables for larp's chunk loader (LARP_CHUNKS_ATLAS=1), written beside the pipeline blobs.

    python -I atlas_cells.py <work dir> <out dir>

atlas-effects.txt   one line per (effect, variant) key:  e <effect id> <p|s> <key>
                    p = a non-skinned technique's pass, s = a skinned one's (exact, by shader container hash)
atlas-cells.txt     one line per 25 m cell holding map objects:  c <cx> <cy> <all ids,...|-> <plain ids,...|->
                    all: effects of fragments / boned drawables there (both variants);
                    plain: effects only on plain drawables there (non-skinned variant only)
Interior (MLO) entities from mlo/mlo.json (tools/mlo_extract.py) are placed too:
world = instance position + rotate(instance rotation, local position). MLO instance rotations are stored as-is,
plain map entities store the conjugate (1,613 exterior shells at an instance's position confirm it).
All entity sets are included (their state is unknown offline).
"""
import json, os, sys
from collections import defaultdict
sys.path.insert(0, os.path.dirname(__file__))
from common import joaat
hv, out = sys.argv[1], sys.argv[2]
CELL = 25.0
passes = json.load(open(os.path.join(hv, 'esle/effect-passes.json')))
pair2 = defaultdict(set)
for h, e in passes.items():
    for tn, ps in e['techniques']:
        for st, v, p, vh, ph in ps:
            if vh: pair2[(vh, ph)].add((h, 's' if 'skinned' in tn else 'p'))
ek = defaultdict(set)
for l in open(os.path.join(hv, 'esle/pipeline-keys-state.tsv'), encoding='utf-8'):
    p = l.rstrip('\n').split('\t')
    if p[0] == 'key' or p[1] == '1' or len(p) < 6 or not p[5]: continue
    hs = p[5].split()
    for h, var in pair2.get((hs[0], hs[1] if len(hs) > 1 else ''), ()): ek[(h, var)].add(p[0])
# Quad-mask variants (keydump quad=1): same programs as their base key, made when the title asks for the quad
# mask. Each goes with its base key's (effect, variant) entries.
by_key = defaultdict(set)
for ev, ks in ek.items():
    for k in ks: by_key[k].add(ev)
n_quad = 0
for l in open(os.path.join(hv, 'esle/pipeline-keys-state.tsv'), encoding='utf-8'):
    p = l.rstrip(chr(10)).split(chr(9))
    if len(p) > 2 and p[1] == '1' and p[2] in by_key:
        for ev in by_key[p[2]]: ek[ev].add(p[0])
        n_quad += 1
print('quad-mask variants added', n_quad)
effs = sorted({h for h, _ in ek}); eid = {h: i for i, h in enumerate(effs)}
plain_of = {}; eff_of = {}
for m in json.load(open(os.path.join(hv, 'models/levels/models/manifest.json')))['Items']:
    if not m.get('Materials'): continue
    a = joaat(m['Name'].rsplit('.', 1)[0])
    plain_of[a] = not m['IsFragment'] and not m['HasBoneBindings']
    eff_of.setdefault(a, set()).update(x['Shader'].lower() for x in m['Materials'])
full = defaultdict(set); plain = defaultdict(set)
for line in open(os.path.join(hv, 'entities.jsonl')):
    e = json.loads(line); a = int(e['archetype'], 16)
    if a not in eff_of: continue
    x, y, z = e['position']; c = (int(x // CELL), int(y // CELL))
    ids = {eid[h] for h in eff_of[a] if h in eid}
    (plain if plain_of[a] else full)[c].update(ids)
def rot(q, v):
    x, y, z, w = q; vx, vy, vz = v
    tx = 2 * (y * vz - z * vy); ty = 2 * (z * vx - x * vz); tz = 2 * (x * vy - y * vx)
    return (vx + w * tx + (y * tz - z * ty), vy + w * ty + (z * tx - x * tz), vz + w * tz + (x * ty - y * tx))
mlo_path = os.path.join(hv, 'mlo/mlo.json'); n_int = 0; int_cells = set()
if os.path.exists(mlo_path):
    M = json.load(open(mlo_path))
    for i in M['inst']:
        q = i['rotation']; px, py, pz = i['position']
        for e in M['mlo'].get(i['archetype'], {}).get('ents', ()):
            a = int(e[0], 16)
            if a not in eff_of: continue
            dx, dy, dz = rot(q, e[1:4]); c = (int((px + dx) // CELL), int((py + dy) // CELL))
            ids = {eid[h] for h in eff_of[a] if h in eid}
            (plain if plain_of[a] else full)[c].update(ids); n_int += 1; int_cells.add(c)
    print(f'interiors: {len(M["inst"])} placements, {n_int} entities with models, {len(int_cells)} cells')
with open(os.path.join(out, 'atlas-effects.txt'), 'w', newline='\n') as f:
    n = 0
    for (h, var), ks in sorted(ek.items()):
        for k in sorted(ks): f.write(f'e {eid[h]} {var} {k}\n'); n += 1
cells = set(full) | set(plain)
with open(os.path.join(out, 'atlas-cells.txt'), 'w', newline='\n') as f:
    for c in sorted(cells):
        a = sorted(full.get(c, ())); b = sorted(plain.get(c, set()) - full.get(c, set()))
        f.write(f"c {c[0]} {c[1]} {','.join(map(str, a)) or '-'} {','.join(map(str, b)) or '-'}\n")
print(f'effects {len(effs)}, effect-key lines {n}, distinct keys {len(set().union(*ek.values()))}, cells {len(cells)}')
