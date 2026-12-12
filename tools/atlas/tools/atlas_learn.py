"""Learning log: classify every first use of a run (chunk-asks.tsv) and keep the misses.

    python -I atlas_learn.py <work dir> <run label> <chunk-asks.tsv> [<atlas dir>]

Per first use: kind (ready / late / not_ahead / made_otherwise), category of the owning effects (map, ped,
vehicle, weapon, particle, ui, screen, water, unknown), quad variant, whether the key is in the Atlas at all and
the distance from the player to the nearest Atlas cell holding it.
Writes ogrenme/<label>-asks.tsv, ogrenme/<label>-summary.md and appends the misses (late + not_ahead) to
ogrenme/kacanlar.tsv (rows of an earlier run with the same label are replaced).
"""
import json, os, sys, math, collections
hv, label, asks_path = sys.argv[1:4]
atlas_dir = sys.argv[4] if len(sys.argv) > 4 else os.path.join(hv, 'esle/v3')
owners = json.load(open(os.path.join(hv, 'esle/key-owners.json')))
quad = {}; names = {}
for l in open(os.path.join(hv, 'esle/pipeline-keys-state.tsv'), encoding='utf-8'):
    p = l.rstrip('\n').split('\t')
    if p[0] == 'key': continue
    quad[p[0]] = p[1] == '1'; names[p[0]] = p[3] if len(p) > 3 else ''
# Atlas: effect id -> keys (p/s), cells
eff_keys = collections.defaultdict(lambda: {'p': set(), 's': set()}); key_effids = collections.defaultdict(set)
for l in open(os.path.join(atlas_dir, 'atlas-effects.txt')):
    _, i, v, k = l.split(); eff_keys[int(i)][v].add(k); key_effids[k].add((int(i), v))
cells_of = collections.defaultdict(list)   # (effect id, variant) -> cells
for l in open(os.path.join(atlas_dir, 'atlas-cells.txt')):
    _, x, y, a, b = l.split(); c = (int(x), int(y))
    for i in ([] if a == '-' else a.split(',')): cells_of[(int(i), 'p')].append(c); cells_of[(int(i), 's')].append(c)
    for i in ([] if b == '-' else b.split(',')): cells_of[(int(i), 'p')].append(c)
map_effects = set()
passes = json.load(open(os.path.join(hv, 'esle/effect-passes.json')))
for e in passes.values(): map_effects.add(e['name'].lower())
def category(effs):
    def one(e):
        if e in map_effects: return 'map'
        if e.startswith(('ped_', 'horse_')) or e in ('hair_resolve', 'standard_hair_accessory', 'standard_with_fur', 'standard_alpha_with_fur', 'standard_fur', 'standard_wrinkle'): return 'ped'
        if 'vehicle' in e or e == 'windshield_wipermask': return 'vehicle'
        if e.startswith('weapon'): return 'weapon'
        if e.startswith(('ptx', 'ptfx', 'firevbuffer', 'vfx_', 'standard_particle')) or e in ('golf_trail', 'map_fires', 'rope_standard'): return 'particle'
        if e.startswith(('scaleform', 'minimap', 'bink', 'imgui')) or e in ('im', 'radar', 'rage_bink', 'qr_code', 'gimg_renderer'): return 'ui'
        if e.startswith('water_'): return 'water'
        return 'screen'
    cs = {one(e) for e in effs}
    for c in ('map', 'ped', 'vehicle', 'weapon', 'particle', 'water', 'ui', 'screen'):
        if c in cs: return c
    return 'unknown'
# Interior test: player inside an MLO instance's box (archetype bbMin/bbMax, rotated by the instance, 1 m margin)
INTS = []
_mp = os.path.join(hv, 'mlo/mlo.json')
if os.path.exists(_mp):
    _M = json.load(open(_mp))
    for i in _M['inst']:
        a = _M['mlo'].get(i['archetype'])
        if a: INTS.append((i['position'], i['rotation'], a['bbmin'], a['bbmax'], i['archetype']))
def inside(x, y, z):
    for (px, py, pz), (qx, qy, qz, qw), mn, mx, name in INTS:
        dx, dy, dz = x - px, y - py, z - pz
        if dx * dx + dy * dy > 90000: continue
        # rotate by the conjugate: world offset -> interior local
        cx, cy, cz, w = -qx, -qy, -qz, qw
        tx = 2 * (cy * dz - cz * dy); ty = 2 * (cz * dx - cx * dz); tz = 2 * (cx * dy - cy * dx)
        lx = dx + w * tx + (cy * tz - cz * ty); ly = dy + w * ty + (cz * tx - cx * tz); lz = dz + w * tz + (cx * ty - cy * tx)
        if mn[0] - 1 <= lx <= mx[0] + 1 and mn[1] - 1 <= ly <= mx[1] + 1 and mn[2] - 2 <= lz <= mx[2] + 2: return name
    return ''
CELL = 25.0
def nearest_cell(k, x, y):
    best = None
    for ev in key_effids.get(k, ()):
        for cx, cy in cells_of.get(ev, ()):
            d = math.hypot((cx + 0.5) * CELL - x, (cy + 0.5) * CELL - y)
            if best is None or d < best: best = d
    return best
rows = [l.rstrip('\n').split('\t') for l in open(asks_path)]
head, rows = rows[0], rows[1:]
odir = os.path.join(hv, 'ogrenme'); os.makedirs(odir, exist_ok=True)
out = []; stat = collections.Counter(); miss_cat = collections.Counter(); miss_why = collections.Counter(); by_cat = collections.Counter(); miss_in = collections.Counter()
for r in rows:
    t, x, y, z, car, kind, near_known, lead_m, lead_s, k = r[:10]
    effs = owners.get(k, []); cat = category(effs) if effs else ('compute' if names.get(k, '').startswith('CS_') else 'unknown')
    if 'MirrorReflection' in names.get(k, ''): cat = 'mirror'   # mirror pass of whatever the mirror sees (peds, vehicles)
    in_atlas = k in key_effids
    d = nearest_cell(k, float(x), float(y)) if in_atlas and x else None
    ring = 150 if car == '1' else 100
    if kind in ('late', 'not_ahead'):
        why = ('late' if kind == 'late' else
               'quad (not in Atlas)' if quad.get(k) and not in_atlas else
               'not in Atlas' if not in_atlas else
               'Atlas has it, nearest cell beyond ring' if d is None or d > ring + 18 else
               'Atlas has it nearby (timing / budget)')
        miss_cat[cat] += 1; miss_why[why] += 1
    else: why = ''
    stat[kind] += 1; by_cat[(cat, kind)] += 1
    room = inside(float(x), float(y), float(z)) if x else ''
    if kind in ('late', 'not_ahead'): miss_in[('in' if room else 'out')] += 1
    out.append([t, x, y, z, car, room, kind, cat, '1' if quad.get(k) else '0', '1' if in_atlas else '0',
                '' if d is None else f'{d:.0f}', why, k, ','.join(effs[:4]), names.get(k, '')])
H = ['t_s', 'x', 'y', 'z', 'in_vehicle', 'interior', 'kind', 'category', 'quad', 'in_atlas', 'atlas_nearest_m', 'why', 'key', 'effects', 'programs']
with open(os.path.join(odir, f'{label}-asks.tsv'), 'w', newline='\n', encoding='utf-8') as f:
    f.write('\t'.join(H) + '\n'); [f.write('\t'.join(o) + '\n') for o in out]
kp = os.path.join(odir, 'kacanlar.tsv'); old = []
if os.path.exists(kp): old = [l for l in open(kp, encoding='utf-8').read().splitlines()[1:] if l.split('\t')[0] != label]
with open(kp, 'w', newline='\n', encoding='utf-8') as f:
    f.write('\t'.join(['run'] + H) + '\n')
    for l in old: f.write(l + '\n')
    for o in out:
        if o[6] in ('late', 'not_ahead'): f.write('\t'.join([label] + o) + '\n')
asked = stat['ready'] + stat['late'] + stat['not_ahead']
md = [f'# {label}', '', f'First uses: {len(rows)} (made_otherwise {stat["made_otherwise"]}: made before, no stall).',
      f'Could be made ahead: {asked}; ready {stat["ready"]} ({100 * stat["ready"] / max(1, asked):.1f} %), late {stat["late"]}, not ahead {stat["not_ahead"]}.', '',
      '| Category | ready | late | not ahead | made otherwise |', '|---|---|---|---|---|']
for c in sorted({c for c, _ in by_cat}):
    md.append(f'| {c} | {by_cat[(c, "ready")]} | {by_cat[(c, "late")]} | {by_cat[(c, "not_ahead")]} | {by_cat[(c, "made_otherwise")]} |')
md += ['', f'Where the misses were: inside an interior {miss_in["in"]}, outside {miss_in["out"]}.', '', 'Why they were missed:', ''] + [f'- {w}: {n}' for w, n in miss_why.most_common()]
open(os.path.join(odir, f'{label}-summary.md'), 'w', encoding='utf-8', newline='\n').write('\n'.join(md) + '\n')
print('\n'.join(md))
