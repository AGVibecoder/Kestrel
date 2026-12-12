"""Data for the Atlas viewer (viewer/atlas.html): every 25 m cell with its exact pipelines.

    python -I atlas_viewer.py <work> <dir with atlas-cells.txt, atlas-effects.txt> [--run <label-asks.tsv>] [--trace <play.log|chunk-timeline.tsv>] [--route <label-route.json>]

Writes <work>/viewer/atlas-data.js and copies viewer/atlas.html beside it; open <work>/viewer/atlas.html.
The data is derived from your copy of the game: it stays in your work dir, never in this package.
--trace draws the run's path (larp's "pipeline chunks: player" log lines every 2 s, or chunk-timeline.tsv every 10 s).
--run adds one run's first uses (atlas_learn.py's <label>-asks.tsv) as dots: ready / late / missed, with category.

Effect ids in atlas-cells.txt are the index in the sorted list of effect hashes that own keys, as atlas_cells.py
numbers them; this rebuilds the same list from effect-passes.json and pipeline-keys-state.tsv.
"""
import collections, json, os, sys

args = sys.argv[1:]
run = trace_file = None
if '--run' in args:
    i = args.index('--run'); run = args[i + 1]; del args[i:i + 2]
if '--trace' in args:
    i = args.index('--trace'); trace_file = args[i + 1]; del args[i:i + 2]
route = None
if '--route' in args:   # atlas_route.py's <label>-route.json
    i = args.index('--route'); route = json.load(open(args[i + 1])); del args[i:i + 2]
hv, atlas_dir = args[0], args[1]
here = os.path.dirname(os.path.abspath(__file__))
out = os.path.join(hv, 'viewer', 'atlas-data.js')

passes = json.load(open(os.path.join(hv, 'esle', 'effect-passes.json')))
pair2 = collections.defaultdict(set)
for h, e in passes.items():
    for tn, ps in e['techniques']:
        for st, v, p, vh, ph in ps:
            if vh: pair2[(vh, ph)].add(h)
names, quad, owners = {}, {}, set()
for l in open(os.path.join(hv, 'esle', 'pipeline-keys-state.tsv'), encoding='utf-8'):
    p = l.rstrip('\n').split('\t')
    if p[0] == 'key' or len(p) < 4: continue
    names[p[0]] = p[3]; quad[p[0]] = p[1] == '1'
    if p[1] != '1' and len(p) >= 6 and p[5]:
        hs = p[5].split()
        owners.update(pair2.get((hs[0], hs[1] if len(hs) > 1 else ''), ()))
effs = sorted(owners)

E = collections.defaultdict(lambda: {'p': [], 's': []})
for l in open(os.path.join(atlas_dir, 'atlas-effects.txt')):
    t = l.split()
    if len(t) == 4 and t[0] == 'e': E[int(t[1])][t[2]].append(t[3])
if max(E) >= len(effs):
    sys.exit(f'effect ids up to {max(E)} but {len(effs)} owning effects rebuilt: tables and work dir differ')

keys = sorted({k for e in E.values() for v in e.values() for k in v})
kix = {k: i for i, k in enumerate(keys)}
EP = {e: sorted(kix[k] for k in v['p']) for e, v in E.items()}
ES = {e: sorted(kix[k] for k in v['s']) for e, v in E.items()}

cells, combo_n, area = [], {}, collections.Counter()
for l in open(os.path.join(atlas_dir, 'atlas-cells.txt')):
    t = l.split()
    if len(t) != 5 or t[0] != 'c': continue
    a = tuple(int(x) for x in t[3].split(',')) if t[3] != '-' else ()
    b = tuple(int(x) for x in t[4].split(',')) if t[4] != '-' else ()
    c = (a, b)
    if c not in combo_n:   # same expansion as larp's Atlas::cell_keys
        s = set()
        for e in a: s.update(EP.get(e, ())); s.update(ES.get(e, ()))
        for e in set(b) - set(a): s.update(EP.get(e, ()))
        combo_n[c] = len(s)
    for e in set(a) | set(b): area[e] += 1
    cells.append([int(t[1]), int(t[2]), '.'.join(map(str, a)), '.'.join(map(str, b)), combo_n[c]])

eff = []
for i, h in enumerate(effs):
    eff.append([passes.get(h, {}).get('name') or h, EP.get(i, []), ES.get(i, []), area[i]])

asks = []
if run:
    for l in open(run, encoding='utf-8'):
        p = l.rstrip('\n').split('\t')
        if p[0] == 't_s' or len(p) < 14: continue
        if p[6] == 'made_otherwise': continue
        asks.append([float(p[1]), float(p[2]), p[6], p[7], p[11], p[12], p[13]])

trace = []
if trace_file:
    import re
    if trace_file.endswith('.tsv'):
        rows = [l.rstrip('\n').split('\t') for l in open(trace_file, encoding='utf-8')]
        h = rows[0]
        for r in rows[1:]:
            d = dict(zip(h, r))
            if d.get('x'): trace.append([float(d['x']), float(d['y']), d.get('in_vehicle') == '1'])
    else:
        ansi = re.compile(r'\x1b\[[0-9;]*m')
        pos = re.compile(r'chunks: player x=([-0-9.]+) y=([-0-9.]+) z=[-0-9.]+ in_vehicle=(\w+)')
        for l in open(trace_file, encoding='utf-8', errors='replace'):
            m = pos.search(ansi.sub('', l))
            if m: trace.append([float(m[1]), float(m[2]), m[3] == 'true'])
data = {'route': route, 'trace': trace, 'cellXY': 25, 'keys': keys, 'names': [names.get(k, '') for k in keys], 'quad': [int(quad.get(k, False)) for k in keys],
        'effects': eff, 'cells': cells, 'asks': asks, 'run': os.path.basename(run) if run else ''}
os.makedirs(os.path.dirname(out), exist_ok=True)
with open(out, 'w', encoding='utf-8', newline='\n') as f:
    f.write('window.ATLAS = ' + json.dumps(data, separators=(',', ':')) + ';\n')
import shutil
shutil.copyfile(os.path.join(os.path.dirname(here), 'viewer', 'atlas.html'), os.path.join(os.path.dirname(out), 'atlas.html'))
print(json.dumps({'cells': len(cells), 'effects': len(eff), 'keys': len(keys), 'combos': len(combo_n),
                  'max_keys_in_a_cell': max(c[4] for c in cells), 'asks': len(asks), 'trace': len(trace), 'out': out,
                  'mb': round(os.path.getsize(out) / 1e6, 1)}))
