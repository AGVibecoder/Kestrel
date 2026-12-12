"""Keys the Atlas does not have: every miss of every run with in_atlas=0, one row per key.

    python -I atlas_missing.py <work dir>

Reads <work>/ogrenme/kacanlar.tsv (atlas_learn.py's cumulative misses) and writes
<work>/ogrenme/atlas-disi-anahtarlar.tsv: key, category, seen (times missed), runs, positions (x,y of each miss,
rounded), effects, programs. Sorted by category then by how often seen. Run it after atlas_learn.py.
"""
import collections, os, sys

hv = sys.argv[1]
src = os.path.join(hv, 'ogrenme', 'kacanlar.tsv')
out = os.path.join(hv, 'ogrenme', 'atlas-disi-anahtarlar.tsv')
rows = open(src, encoding='utf-8').read().splitlines()
head = rows[0].split('\t')
col = {n: i for i, n in enumerate(head)}
keys = collections.OrderedDict()
for line in rows[1:]:
    p = line.split('\t')
    if len(p) < len(head) or p[col['in_atlas']] != '0':
        continue
    k = p[col['key']]
    e = keys.setdefault(k, {'category': p[col['category']], 'seen': 0, 'runs': [], 'positions': [],
                            'effects': p[col['effects']], 'programs': p[col['programs']]})
    e['seen'] += 1
    if p[col['run']] not in e['runs']:
        e['runs'].append(p[col['run']])
    pos = '%d,%d' % (round(float(p[col['x']])), round(float(p[col['y']])))
    if pos not in e['positions']:
        e['positions'].append(pos)
with open(out, 'w', encoding='utf-8', newline='\n') as f:
    f.write('key\tcategory\tseen\truns\tpositions\teffects\tprograms\n')
    for k, e in sorted(keys.items(), key=lambda kv: (kv[1]['category'], -kv[1]['seen'])):
        f.write('\t'.join([k, e['category'], str(e['seen']), ' '.join(e['runs']), ' '.join(e['positions'][:8]),
                           e['effects'], e['programs']]) + '\n')
by = collections.Counter(e['category'] for e in keys.values())
print({'keys': len(keys), 'by_category': dict(by.most_common()), 'out': out})
