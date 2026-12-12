"""Verification route: the fewest places on the map that show a set of shaders, in driving order.

    python -I atlas_route.py <work> <dir with the atlas tables> [targets] [--start x,y] [--within M] [--label NAME]

targets (any mix, repeatable):
    --priority <work>/gpu/<label>-priority.tsv --top N   the N heaviest rows of gpu_priority.py that have keys
    --effect NAME          every Atlas key of an effect (exact effect name)
    --key KEY              one pipeline key
    --shader HASH          every key using that 16-hex shader (vertex, mesh or pixel), as larp logs name shaders
    --all                  every key the Atlas places: a route that shows every map shader (translator tests)
--start   where the route begins (default: chunk-last-position.txt in the atlas dir, else 0,0)
--within  only cells within M metres of the start (a local route; default: the whole map)

Picks cells greedily (most targets not yet covered; ties: nearest), then orders them nearest-first from the start.
A key counts as shown in a cell the way larp's chunk loader expands cells: a plain (non-skinned) pass is shown where
its effect is on any object, a skinned pass only where its effect is on a fragment or a boned drawable.
Targets the Atlas cannot place (screen, lighting, UI, peds, weapons, grass batches...) are listed apart: they show
wherever the game draws them, not at a place.

Writes <work>/gpu/<label>-route.md, <label>-route.tsv and <label>-route.json (atlas_viewer.py --route draws it).
"""
import collections, json, math, os, sys

args = sys.argv[1:]
def take(flag, many=False):
    out = []
    while flag in args:
        i = args.index(flag); out.append(args[i + 1]); del args[i:i + 2]
    return out if many else (out[-1] if out else None)
pri, top = take('--priority'), int(take('--top') or 20)
want_eff, want_key, want_sh = take('--effect', True), take('--key', True), take('--shader', True)
start, within, label = take('--start'), take('--within'), take('--label') or 'route'
every = '--all' in args
if every: args.remove('--all')
hv, atlas_dir = args[0], args[1]
C = 25.0

passes = json.load(open(os.path.join(hv, 'esle', 'effect-passes.json')))
pair2 = collections.defaultdict(set)
for h, e in passes.items():
    for tn, ps in e['techniques']:
        for st, v, p, vh, ph in ps:
            if vh: pair2[(vh, ph)].add(h)
names, shaders_of, owners = {}, {}, set()
for l in open(os.path.join(hv, 'esle', 'pipeline-keys-state.tsv'), encoding='utf-8'):
    p = l.rstrip('\n').split('\t')
    if p[0] == 'key' or len(p) < 4: continue
    names[p[0]] = p[3]
    if len(p) >= 6 and p[5]:
        shaders_of[p[0]] = p[5].split()
        if p[1] != '1':
            hs = p[5].split(); owners.update(pair2.get((hs[0], hs[1] if len(hs) > 1 else ''), ()))
effs = sorted(owners)
ename = [passes.get(h, {}).get('name') or h for h in effs]

key_ev = collections.defaultdict(set)   # key -> {(effect id, 'p'|'s')}
for l in open(os.path.join(atlas_dir, 'atlas-effects.txt')):
    t = l.split()
    if len(t) == 4 and t[0] == 'e': key_ev[t[3]].add((int(t[1]), t[2]))

# Targets: key -> why it is wanted.
targets = collections.OrderedDict()
if pri:
    rows = [l.rstrip('\n').split('\t') for l in open(pri, encoding='utf-8')]
    h = rows[0]; n = 0
    for r in rows[1:]:
        d = dict(zip(h, r))
        if not d.get('keys'): continue
        n += 1
        if n > top: break
        for k in d['keys'].split(','): targets.setdefault(k, f"#{d['rank']} {d['ms_frame']} ms: {d['programs'][:70]}")
for e in want_eff:
    ids = [i for i, n in enumerate(ename) if n == e]
    for k, evs in key_ev.items():
        if any(i in ids for i, _ in evs): targets.setdefault(k, f'effect {e}')
if every:
    for k, evs in key_ev.items(): targets.setdefault(k, 'every map key: ' + ','.join(sorted({ename[e] for e, _ in evs}))[:60])
for k in want_key: targets.setdefault(k, 'key')
for s in want_sh:
    for k, hs in shaders_of.items():
        if s in hs: targets.setdefault(k, f'shader {s}')
if not targets:
    sys.exit('no targets: give --priority/--effect/--key/--shader')
placed = {k for k in targets if k in key_ev}
unplaced = [k for k in targets if k not in key_ev]

if start:
    sx, sy = (float(v) for v in start.split(','))
else:
    lp = os.path.join(atlas_dir, 'chunk-last-position.txt')
    v = open(lp).read().split() if os.path.exists(lp) else []
    sx, sy = (float(v[0]), float(v[1])) if len(v) >= 2 else (0.0, 0.0)

# Per effect, the target keys a cell shows: plain passes on any object, skinned ones on fragments/boned drawables.
kp, ks = collections.defaultdict(set), collections.defaultdict(set)
for k in placed:
    for e, var in key_ev[k]: (kp if var == 'p' else ks)[e].add(k)
cells = []
for l in open(os.path.join(atlas_dir, 'atlas-cells.txt')):
    t = l.split()
    if len(t) != 5 or t[0] != 'c': continue
    a = [int(x) for x in t[3].split(',')] if t[3] != '-' else []
    b = [int(x) for x in t[4].split(',')] if t[4] != '-' else []
    cov = set()
    for e in a: cov |= kp.get(e, set()) | ks.get(e, set())
    for e in b: cov |= kp.get(e, set())
    if not cov: continue
    x, y = (int(t[1]) + .5) * C, (int(t[2]) + .5) * C
    if within and math.hypot(x - sx, y - sy) > float(within): continue
    cells.append((x, y, cov, a, b))

left, picked = set(placed), []
while left:
    best = max(cells, key=lambda c: (len(c[2] & left), -math.hypot(c[0] - sx, c[1] - sy)), default=None)
    if not best or not best[2] & left: break
    picked.append((best, best[2] & left)); left -= best[2]
# Driving order: nearest first from the start.
order, at, todo = [], (sx, sy), picked[:]
while todo:
    nxt = min(todo, key=lambda p: math.hypot(p[0][0] - at[0], p[0][1] - at[1]))
    todo.remove(nxt); order.append(nxt); at = (nxt[0][0], nxt[0][1])

out = os.path.join(hv, 'gpu'); os.makedirs(out, exist_ok=True)
stops, total, at = [], 0.0, (sx, sy)
for i, ((x, y, cov, a, b), new) in enumerate(order, 1):
    d = math.hypot(x - at[0], y - at[1]); total += d; at = (x, y)
    shown_effects = sorted({ename[e] for k in new for e, _ in key_ev[k] if e in set(a) | set(b)})
    stops.append({'n': i, 'x': round(x), 'y': round(y), 'leg_m': round(d), 'keys': sorted(new),
                  'effects': shown_effects, 'why': sorted({targets[k] for k in new})})
json.dump({'start': [sx, sy], 'stops': stops, 'unplaced': unplaced}, open(os.path.join(out, f'{label}-route.json'), 'w'))
with open(os.path.join(out, f'{label}-route.tsv'), 'w', encoding='utf-8', newline='\n') as f:
    f.write('stop\tx\ty\tleg_m\tkeys\teffects\twhy\n')
    for s in stops:
        f.write(f"{s['n']}\t{s['x']}\t{s['y']}\t{s['leg_m']}\t{','.join(s['keys'])}\t{','.join(s['effects'])}\t{' | '.join(s['why'])}\n")
md = [f'# Route: {label}', '',
      f'Start {sx:.0f}, {sy:.0f}. Targets: {len(targets)} keys, {len(placed)} placed by the Atlas, {len(unplaced)} not placed. '
      f'{len(stops)} stops cover {len(placed) - len(left)} of the placed keys; {total / 1000:.1f} km in straight lines.', '',
      '| stop | x, y | leg | for (target: programs) | effects placed there |', '|---|---|---|---|---|']
for s in stops:
    md.append(f"| {s['n']} | {s['x']}, {s['y']} | {s['leg_m']} m | {'<br>'.join(s['why'][:8])} | {', '.join(s['effects'][:8])} |")
if left:
    md += ['', f'{len(left)} placed keys not covered (outside --within):', ''] + [f'- {k} {names.get(k, "")}' for k in sorted(left)]
if unplaced:
    md += ['', '## Not placed by the map (shown wherever the game draws them)', '']
    by_why = collections.OrderedDict()
    for k in unplaced: by_why.setdefault(targets[k], []).append(k)
    md += [f'- {w} ({len(ks)} keys)' for w, ks in by_why.items()]
open(os.path.join(out, f'{label}-route.md'), 'w', encoding='utf-8', newline='\n').write('\n'.join(md) + '\n')
print(json.dumps({'targets': len(targets), 'placed': len(placed), 'unplaced': len(unplaced), 'stops': len(stops),
                  'covered': len(placed) - len(left), 'km': round(total / 1000, 1), 'start': [sx, sy]}))
