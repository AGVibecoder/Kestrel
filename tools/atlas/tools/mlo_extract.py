"""Interior (MLO) archetypes with their entities, and their placements, from levels.rpf.

    python -I mlo_extract.py <start> <limit> <out.jsonl>

Decoded 2026-12-08 (0DRP v122 meta, schema in each resource):
  09cc28be (592 B) = MLO instance in map files: CEntityDef layout (archetypeName +68, position +56,
                     rotation quaternion +16, key64 +32) + interior fields.
  10506455 (544 B) = MLO archetype in type files: name hash +120, bbMin +64, bbMax +76; arrays from +192
                     (entities, rooms, portals, ...). Its entities are reached through pointer arrays and
                     nested structs (rooms / groups); every CEntityDef (ce501483) reached is one interior entity.
  Array = <u64 ref> <u16 count> <u16 capacity>; ref = block index (1-based, low 12 bits) | byte offset << 20.
Writes lines {"t":"inst",...} and {"t":"mlo","name":..,"ents":[[archetype, x, y, z, qx, qy, qz, qw, lod_dist]...]}.
"""
import json, struct, sys, zlib
import os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import game_file, leonida
leonida()
import world_index as WI
INST, MLO, ENT, PTRS = 0x09CC28BE, 0x10506455, 0xCE501483, 0x00000007
seen = set(); out = open(sys.argv[3], 'w', newline='\n'); stats = {'inst': 0, 'mlo': 0, 'ents': 0}
u32 = lambda b, o: struct.unpack_from('<I', b, o)[0]
f3 = lambda b, o: list(struct.unpack_from('<3f', b, o))
f4 = lambda b, o: list(struct.unpack_from('<4f', b, o))

def schema(b):
    nst = WI._u16(b, 0x48); st = WI._ptr(WI._u64(b, 0x28), len(b)); S = {}
    for i in range(nst):
        o = st + 32 * i
        S[WI._u32(b, o)] = (WI._u32(b, o + 0x18), WI._members(b, WI._ptr(WI._u64(b, o + 0x10), len(b)), WI._u16(b, o + 0x1E), len(b)) or {})
    it = WI._ptr(WI._u64(b, 0x38), len(b)); B = []
    for i in range(WI._u16(b, 0x4C)):
        o = it + 16 * i
        B.append((WI._u32(b, o), WI._u32(b, o + 4), WI._ptr(WI._u64(b, o + 8), len(b))))
    return S, B

def ref(B, v):
    bi, off = (v & 0xFFF) - 1, v >> 20
    if not 0 <= bi < len(B) or B[bi][2] is None or off >= B[bi][1]: return None
    return B[bi][0], B[bi][2] + off

def walk(b, S, B, name, at, got, seen_rec, depth=0):
    if (name, at) in seen_rec or depth > 8 or name not in S: return
    seen_rec.add((name, at))
    if name == ENT:
        got.append(at); return
    size, ms = S[name]
    for h, (moff, ty, _, _, mref) in ms.items():
        if h == 0x100: continue
        if ty == 0x05 and mref in S:
            walk(b, S, B, mref, at + moff, got, seen_rec, depth + 1)
        elif ty == 0x52:
            v = WI._u64(b, at + moff); cnt = WI._u16(b, at + moff + 8)
            r = ref(B, v) if v else None
            if not r or not cnt: continue
            tname, toff = r
            if tname == PTRS:
                for i in range(cnt):
                    p = ref(B, WI._u64(b, toff + 8 * i))
                    if p: walk(b, S, B, p[0], p[1], got, seen_rec, depth + 1)
            elif tname in S:
                tsz = S[tname][0]
                for i in range(cnt): walk(b, S, B, tname, toff + i * tsz, got, seen_rec, depth + 1)

def handle(b):
    S, B = schema(b)
    if INST not in S and MLO not in S: return
    k = (len(b), zlib.crc32(b))
    if k in seen: return
    seen.add(k)
    for name, size, at in B:
        if at is None: continue
        if name == INST:
            for i in range(size // S[INST][0]):
                o = at + i * S[INST][0]
                out.write(json.dumps({'t': 'inst', 'archetype': f'{u32(b, o + 68):08x}', 'key': f'{WI._u64(b, o + 32):016x}',
                                      'position': f3(b, o + 56), 'rotation': f4(b, o + 16)}) + '\n'); stats['inst'] += 1
        elif name == MLO:
            for i in range(size // S[MLO][0]):
                o = at + i * S[MLO][0]; got = []
                walk(b, S, B, MLO, o, got, set())
                ents = [[f'{u32(b, e + 68):08x}'] + [round(x, 3) for x in f3(b, e + 56) + f4(b, e + 16)] + [round(struct.unpack_from('<f', b, e + 96)[0], 1)] for e in got]
                out.write(json.dumps({'t': 'mlo', 'name': f'{u32(b, o + 120):08x}', 'bbmin': f3(b, o + 64), 'bbmax': f3(b, o + 76),
                                      'ent_blocks': sum(s // 144 for n, s, a in B if n == ENT), 'ents': ents}) + '\n')
                stats['mlo'] += 1; stats['ents'] += len(ents)

orig = WI.parse_resource
def probe(b, collect=None):
    r = orig(b, collect)
    if r is not None and not WI._needs_continuation(b):
        try: handle(b)
        except Exception as e: print('error', repr(e), file=sys.stderr)
    return r
WI.parse_resource = probe
rows, st = WI.scan_rpf(game_file('levels.rpf'),int(sys.argv[1]), int(sys.argv[2]))
print(json.dumps({**st, **stats}))
