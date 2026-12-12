"""Every pipeline key -> the effects (all 490 descriptors in shaders.rpf) owning all of its programs.

    python -I key_owners.py <work dir>      writes esle/key-owners.json {key: [effect, ...]}

Program ownership as in all_effects.py (container hash of each vs/ms/ps program, per-effect copies make it exact).
"""
import json, mmap, os, re, struct, sys, zlib, blake3, collections
hv = sys.argv[1]
idx = sorted(json.load(open(os.path.join(hv, 'carve/dxbc/index.json'))), key=lambda x: x['offset'])
Vi = [x for x in idx if x['stage'] in ('vs', 'ms')]; Pi = [x for x in idx if x['stage'] == 'ps']
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import game_file
_f = open(game_file('shaders.rpf'), 'rb'); m = mmap.mmap(_f.fileno(), 0, access=mmap.ACCESS_READ)
def h(x):
    o = x['offset']; q = m.find(b'\x00', o + 1) + 1; a, c, b, size = struct.unpack_from('<4I', m, q + 1)
    try: return blake3.blake3(zlib.decompressobj(-15).decompress(m[q + 17:q + 17 + max(a, b) + 64])[:x['size']]).hexdigest()[:16]
    except zlib.error: return ''
VH = [h(x) for x in Vi]; PH = [h(x) for x in Pi]
owner = collections.defaultdict(set)
lo, hi = min(x['offset'] for x in idx) - 50_000_000, max(x['offset'] for x in idx) + 50_000_000
names = set()
for mt in re.finditer(rb'([\x03-\x50])([a-z][a-z0-9_]{1,78})\x00', m[max(0, lo):hi]):
    if mt.group(1)[0] != len(mt.group(2)) + 1: continue
    p = max(0, lo) + mt.end() + 4; ls = []
    for _ in range(2):
        n = struct.unpack_from('<I', m, p)[0]
        if not 0 < n < 600: break
        ls.append(struct.unpack_from(f'<{n}I', m, p + 4)); p += 4 + 4 * n
    if len(ls) < 2 or max(ls[0]) >= len(VH) or max(ls[1]) >= len(PH): continue
    if any(b <= a for a, b in zip(ls[0], ls[0][1:])): continue
    name = mt.group(2).decode(); names.add(name)
    for i in ls[0]: owner[VH[i]].add(name)
    for i in ls[1]: owner[PH[i]].add(name)
out = {}
for l in open(os.path.join(hv, 'esle/pipeline-keys-state.tsv'), encoding='utf-8'):
    p = l.rstrip('\n').split('\t')
    if p[0] == 'key' or len(p) < 6 or not p[5]: continue
    hs = [x for x in p[5].split() if x]
    effs = set.intersection(*[owner.get(x, set()) for x in hs]) if hs else set()
    if effs: out[p[0]] = sorted(effs)
json.dump(out, open(os.path.join(hv, 'esle/key-owners.json'), 'w'))
print('effects', len(names), 'keys with owner', len(out))
json.dump(sorted(names), open(os.path.join(hv, 'esle/all-effect-names.json'), 'w'))
