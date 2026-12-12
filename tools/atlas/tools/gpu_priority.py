"""GPU priority list: which shaders take the card's time, named and placed by the Atlas.

    python -I gpu_priority.py <work> <dir with the atlas tables> <play log> [<play log> ...] [--label NAME]

Reads larp's `LARP_CARD_TIMES=1` reports ("the card's time by what ran ...", one every 5 s) from one or more logs,
averages each kind of work over all reports (ms per frame), and for every draw pipeline (vertex/mesh + pixel
program) and compute program gives: its programs' names, the effects and techniques (passes) that own them, the
Atlas keys, and on how many 25 m cells of the map those effects are placed (how widespread the cost is). The
pixel programs are also summed over all their pipelines ("by pixel program"), since one pixel program in many
pipelines can be heavy while each pipeline is light.

Writes <work>/gpu/<label>-priority.tsv and <label>-priority.md. Feed the top of the list to atlas_route.py to get
the places that show those shaders (to measure an optimization there and to check it visually).

The reports are per scene: a standing bench scene ranks that scene. Run with LARP_CARD_TIMES=1 on a route that
covers the kinds of places you care about (city, countryside, interiors, night) for a list that holds in general.
Timestamps cost the card a little; compare optimizations with the same setting.
"""
import collections, json, os, re, sys

args = sys.argv[1:]
label = 'gpu'
if '--label' in args:
    i = args.index('--label'); label = args[i + 1]; del args[i:i + 2]
hv, atlas_dir, logs = args[0], args[1], args[2:]

ansi = re.compile(r'\x1b\[[0-9;]*m')
head = re.compile(r"the card's time by what ran \(LARP_CARD_TIMES\), per frame over (\d+) frames: graphics queue ([0-9.]+) ms")
item = re.compile(r'^(.*) ([0-9.]+) \(([0-9.]+), ([0-9.]+)\)$')
sums, frames_all, gfx_ms, reports = collections.Counter(), 0, 0.0, 0
by_pixel = collections.Counter()
seen_in = collections.Counter()
for log in logs:
    for line in open(log, encoding='utf-8', errors='replace'):
        line = ansi.sub('', line).rstrip('\n')
        m = head.search(line)
        if not m: continue
        frames = int(m[1]); frames_all += frames; gfx_ms += float(m[2]) * frames; reports += 1
        body = line.split('(stretches a frame, the longest stretch in ms): ', 1)[-1]
        heavy, _, thirty = body.partition('; the draws of all pipelines by their last stage')
        for part in heavy.split('; '):
            mm = item.match(part.strip())
            if mm: sums[mm[1]] += float(mm[2]) * frames; seen_in[mm[1]] += 1
        thirty = thirty.split(': ', 1)[-1]
        for part in thirty.split('; '):
            t = part.strip().rsplit(' ', 1)
            if len(t) == 2:
                try: by_pixel[t[0]] += float(t[1]) * frames
                except ValueError: pass
if not reports:
    sys.exit('no LARP_CARD_TIMES reports in the logs')

# Shader hash -> program name, effects, techniques; program pair -> keys.
names, pair_keys = {}, collections.defaultdict(set)
for l in open(os.path.join(hv, 'esle', 'pipeline-keys-state.tsv'), encoding='utf-8'):
    p = l.rstrip('\n').split('\t')
    if p[0] == 'key' or len(p) < 6 or not p[5]: continue
    hs = p[5].split(); ns = p[3].split(' + ')
    for h, n in zip(hs, ns): names[h] = n.replace(' (quad mask)', '')
    if p[1] != '1': pair_keys[tuple(hs)].add(p[0])
passes = json.load(open(os.path.join(hv, 'esle', 'effect-passes.json')))
eff_of_hash, tech_of_hash, owners = collections.defaultdict(set), collections.defaultdict(set), set()
pair2 = collections.defaultdict(set)
for h, e in passes.items():
    name = e.get('name') or h
    for tn, ps in e['techniques']:
        for st, v, p, vh, ph in ps:
            for x in (vh, ph):
                if x: eff_of_hash[x].add(name); tech_of_hash[x].add(tn)
            if vh: pair2[(vh, ph)].add(h)
key_owners = json.load(open(os.path.join(hv, 'esle', 'key-owners.json'))) if os.path.exists(os.path.join(hv, 'esle', 'key-owners.json')) else {}

# Effect name -> cells it is placed on (Atlas), rebuilt as atlas_cells.py numbers effects.
for hs, ks in pair_keys.items():
    owners.update(pair2.get((hs[0], hs[1] if len(hs) > 1 else ''), ()))
effs = sorted(owners)
area = collections.Counter()
for l in open(os.path.join(atlas_dir, 'atlas-cells.txt')):
    t = l.split()
    if len(t) != 5 or t[0] != 'c': continue
    ids = set()
    for col in (t[3], t[4]):
        if col != '-': ids.update(int(x) for x in col.split(','))
    for i in ids: area[(passes.get(effs[i], {}).get('name') or effs[i])] += 1
total_cells = sum(1 for l in open(os.path.join(atlas_dir, 'atlas-cells.txt')) if l.startswith('c '))

hexre = re.compile(r'\b(vertex|mesh|pixel|compute) ([0-9a-f]{16})\b')
rows = []
for kind, ms in sums.most_common():
    hs = [h for _, h in hexre.findall(kind)]
    if kind.startswith('draws: '): what = 'draws'
    elif kind.startswith('compute '): what = 'compute'
    else: what = 'other'
    effects, techs, keys = set(), set(), set()
    for h in hs:
        effects |= eff_of_hash.get(h, set()); techs |= tech_of_hash.get(h, set())
    if hs: keys = pair_keys.get(tuple(hs), set())
    if not effects:
        for k in keys: effects |= set(key_owners.get(k, []))
    cells = max((area.get(e, 0) for e in effects), default=0)
    rows.append({'ms': ms / frames_all, 'share': ms / gfx_ms if gfx_ms else 0, 'kind': what, 'work': kind,
                 'programs': ' + '.join(names.get(h, h) for h in hs), 'effects': sorted(effects), 'techniques': sorted(techs),
                 'keys': sorted(keys), 'cells': cells, 'reports': seen_in[kind]})
pix = [{'ms': ms / frames_all, 'work': k, 'program': names.get(k.split()[-1], k), 'effects': sorted(eff_of_hash.get(k.split()[-1], set())),
        'cells': max((area.get(e, 0) for e in eff_of_hash.get(k.split()[-1], set())), default=0)} for k, ms in by_pixel.most_common()]

out = os.path.join(hv, 'gpu'); os.makedirs(out, exist_ok=True)
with open(os.path.join(out, f'{label}-priority.tsv'), 'w', encoding='utf-8', newline='\n') as f:
    f.write('rank\tms_frame\tshare\tkind\twork\tprograms\teffects\ttechniques\tatlas_cells\tin_reports\tkeys\n')
    rank = 0
    for r in rows:
        if r['kind'] != 'other': rank += 1
        r['rank'] = rank if r['kind'] != 'other' else '-'
        f.write(f"{r['rank']}\t{r['ms']:.3f}\t{r['share']:.3f}\t{r['kind']}\t{r['work']}\t{r['programs']}\t{','.join(r['effects'])}\t"
                f"{','.join(r['techniques'])}\t{r['cells']}\t{r['reports']}\t{','.join(r['keys'])}\n")
md = [f'# GPU priority: {label}', '',
      f'{reports} reports, {frames_all} frames, graphics queue {gfx_ms / frames_all:.2f} ms a frame on average. '
      f'Atlas cells with map objects: {total_cells:,}. "cells" = the most widespread owning effect\'s cells '
      '(0 = not placed by the map: screen, lighting, UI, peds...).', '',
      '## Draw pipelines and compute programs (heaviest)', '',
      '| # | ms/frame | share | kind | programs | effects (techniques) | cells |', '|---|---|---|---|---|---|---|']
for r in [r for r in rows if r['kind'] != 'other'][:40]:
    i = r['rank']
    eff = ', '.join(r['effects'][:4]) + (' ...' if len(r['effects']) > 4 else '')
    tech = ', '.join(r['techniques'][:3])
    md.append(f"| {i} | {r['ms']:.3f} | {100 * r['share']:.1f} % | {r['kind']} | {r['programs'][:90]} | {eff}{' (' + tech + ')' if tech else ''} | {r['cells']:,} |")
md += ['', '## By pixel program (summed over all its pipelines)', '', '| # | ms/frame | program | effects | cells |', '|---|---|---|---|---|']
for i, r in enumerate(pix[:30], 1):
    md.append(f"| {i} | {r['ms']:.3f} | {r['program']} | {', '.join(r['effects'][:4])} | {r['cells']:,} |")
md += ['', '## Not shader work (layer, gaps between lists)', '', '| ms/frame | what |', '|---|---|']
for r in [r for r in rows if r['kind'] == 'other'][:12]:
    md.append(f"| {r['ms']:.3f} | {r['work']} |")
open(os.path.join(out, f'{label}-priority.md'), 'w', encoding='utf-8', newline='\n').write('\n'.join(md) + '\n')
print(json.dumps({'reports': reports, 'frames': frames_all, 'kinds': len(rows), 'named': sum(1 for r in rows if r['programs'] and not r['programs'].startswith(tuple('0123456789abcdef'))),
                  'with_effects': sum(1 for r in rows if r['effects']), 'out': out}))
