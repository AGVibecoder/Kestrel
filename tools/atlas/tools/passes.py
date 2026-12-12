"""Technique -> pass (vs, ps, render state) for every effect in shaders.rpf.

    python -I passes.py <work dir>

Descriptor tail after the program lists (decoded 2026-12-08):
  ... sampler states ...
  <u32 n> n x (u16 name offset [bit 15 set on most "skinned" names], u8 group, u8 ?)   technique table
  <u32 r> 14 bytes, then r x 24-byte pass records, starting at the u16 marker:
      <u16 marker> <u16 block offset> <4 state bytes> 00 <k> <vs> <ps> <8 x 00> <u32 flags>
  ... per-pass binding blocks ... technique name pool: "\0name\0name..." (offsets point into it)
Entry i names technique i; record i is its pass. vs/ps are 1-based into list 0 (vs+ms) / list 1 (ps); 0 = none.
Writes esle/effect-passes.json: effect hash -> {name, techniques: [[technique, state, vs, ps]]}.
"""
import json, mmap, os, re, struct, sys
from collections import Counter
hv = sys.argv[1]
clean = lambda n: re.search(r'[A-Za-z][A-Za-z0-9_:]*_[0-9a-f]{8}_Wrapped$', n).group()[:-8]
idx = sorted(json.load(open(os.path.join(hv, 'carve/dxbc/index.json'))), key=lambda x: x['offset'])
V = [clean(x['name']) for x in idx if x['stage'] in ('vs', 'ms')]
P = [clean(x['name']) for x in idx if x['stage'] == 'ps']
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import game_file
_f = open(game_file('shaders.rpf'), 'rb'); m = mmap.mmap(_f.fileno(), 0, access=mmap.ACCESS_READ)
names = json.load(open(os.path.join(hv, 'esle/effect-names.json')))
import blake3, zlib
def _hash(x):
    o = x['offset']; q = m.find(b'\x00', o + 1) + 1; a, c, b, size = struct.unpack_from('<4I', m, q + 1)
    try:
        d = zlib.decompressobj(-15).decompress(m[q + 17:q + 17 + max(a, b) + 64])
    except zlib.error:
        BAD.append(x['name']); return ''
    return blake3.blake3(d[:x['size']]).hexdigest()[:16]
BAD = []
VH = [_hash(x) for x in idx if x['stage'] in ('vs', 'ms')]
PH = [_hash(x) for x in idx if x['stage'] == 'ps']
print('program hashes', len(VH) + len(PH), 'failed', len(BAD), BAD[:3])
NAME = re.compile(rb'[A-Za-z][A-Za-z0-9_]{1,80}\x00')
PR = re.compile(rb'[\x02-\xff]\x00\x00\x00\x01\x00\x00[\x00-\x07]')

def table(reg, t):
    n = struct.unpack_from('<I', reg, t)[0]
    if t + 8 + 4 * n > len(reg): return None
    ents = [struct.unpack_from('<HBB', reg, t + 4 + 4 * i) for i in range(n)]
    offs = [e[0] & 0x7fff for e in ents]
    if offs[0] != 1 or any(b <= a for a, b in zip(offs, offs[1:])): return None
    if ents[0][1] != 0 or any(b[1] < a[1] for a, b in zip(ents, ents[1:])): return None
    return ents

def pool(reg, start, offs):
    last = max(offs)
    for x in re.finditer(rb'\x00[a-zA-Z_]', reg[start:]):
        b = start + x.start()
        if b + last >= len(reg): return None
        if all(reg[b + o - 1] == 0 and NAME.match(reg, b + o) for o in offs):
            return b
    return None

def parse(p, l0, l1):
    reg = m[p:p + 80000]
    for mt in PR.finditer(reg[:20000]):
        t = mt.start(); ents = table(reg, t)
        if not ents: continue
        r0 = t + 4 + 4 * len(ents)
        nrec = struct.unpack_from('<I', reg, r0)[0]
        if not len(ents) - 1 <= nrec <= 4 * len(ents) + 8: continue
        base = r0 + 4 + 14
        marker = reg[base:base + 2]
        recs = []
        for i in range(nrec):
            b = reg[base + 24 * i: base + 24 * (i + 1)]
            vs, ps = b[10], b[11]
            ok = b[1] == marker[1] and b[8] == 0
            recs.append((b[4:8].hex(), vs if ok and vs <= len(l0) else -1, ps if ok and ps <= len(l1) else -1))
        if sum(r[1] >= 0 for r in recs) < 0.8 * len(recs): continue
        offs = [e[0] & 0x7fff for e in ents]
        b = pool(reg, base + 24 * len(ents), offs)
        if b is None: continue
        tn = [reg[b + o:reg.index(b'\0', b + o)].decode() for o in offs]
        # technique i owns cnt_i records; technique 0's first record is folded into the header (no programs)
        def prog(T, l, k): return T[l[k - 1]] if k > 0 else ('' if k == 0 else '?')
        def hsh(T, l, k): return T[l[k - 1]] if k > 0 else ''
        res = []; cum = -1
        for i, e in enumerate(ents):
            ps_ = []
            for j in range(cum, cum + max(1, e[2])):
                if 0 <= j < len(recs):
                    st, vs, pp = recs[j]; ps_.append((st, prog(V, l0, vs), prog(P, l1, pp), hsh(VH, l0, vs), hsh(PH, l1, pp)))
            cum += max(1, e[2])
            res.append((tn[i], ps_))
        return res
    return None

out = {}; why = Counter()
for h, name in names.items():
    # names are lowercase in shaders.rpf, materials may spell them otherwise (joaat ignores case)
    for x in re.finditer(re.escape(bytes([len(name) + 1])) + rb'(?i:' + re.escape(name.encode()) + rb')\x00', m):
        p = x.end() + 4; ls = []
        for _ in range(2):
            n = struct.unpack_from('<I', m, p)[0]
            if not 0 < n < 400: break
            ls.append(struct.unpack_from(f'<{n}I', m, p + 4)); p += 4 + 4 * n
        if len(ls) < 2 or max(ls[0]) >= len(V) or max(ls[1]) >= len(P): continue
        r = parse(p, ls[0], ls[1])
        if r:
            out[h] = {'name': name, 'techniques': r}; break
json.dump(out, open(os.path.join(hv, 'esle/effect-passes.json'), 'w'), indent=0)
print(f'effects parsed {len(out)} of {len(names)}')
print('failed:', [n for h, n in names.items() if h not in out])
# semantic check: technique word vs program names
rules = [('skinned', 'Skin'), ('deferred', 'Deferred'), ('wdcascade', 'Cascade'), ('mirror', 'Mirror'),
         ('alphaPrepass', 'AlphaPrepass'), ('alphaTransmission', 'Transmission'), ('puddledetect', 'PuddleDetect'),
         ('entitymask', 'EntityMask'), ('vfxvbuffer', 'VfxVBuffer'), ('_ld_', 'LinearDepth')]
ok = Counter(); bad = Counter(); ex = {}
for e in out.values():
    for tn, passes in e['techniques']:
        vs = ' '.join(p[1] for p in passes); ps = ' '.join(p[2] for p in passes)
        if not vs.strip() and not ps.strip(): continue
        for w, pw in rules:
            if w.lower() in ('_' + tn + '_').lower():
                hit = pw.lower() in (vs + ps).lower()
                (ok if hit else bad)[w] += 1
                if not hit: ex.setdefault(w, (e['name'], tn, vs, ps))
print('rule ok/bad:', {w: (ok[w], bad[w]) for w, _ in rules})
for w, v in ex.items(): print(' miss', w, v)
tot = sum(len(e['techniques']) for e in out.values()); unk = sum(1 for e in out.values() for t in e['techniques'] for q in t[1] if '?' in q[1:])
print(f'techniques {tot}, unreadable records {unk}')
