"""Runs mlo_extract.py over the whole of levels.rpf in parallel windows, then merges the result.

    python -I mlo_scan.py <work dir> [--jobs N]

Writes <work>/mlo/w<i>.jsonl per window and <work>/mlo/mlo.json:
  {"mlo": {archetype hash: {"name", "bbmin", "bbmax", "ents": [[archetype, x, y, z, qx, qy, qz, qw, lod_dist]]}},
   "inst": [{"archetype", "key", "position", "rotation"}]}
Windows overlap a little so no resource is cut; duplicates are dropped at the merge.
"""
import glob, json, os, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import game_file
work = sys.argv[1]
jobs = int(sys.argv[sys.argv.index('--jobs') + 1]) if '--jobs' in sys.argv else os.cpu_count()
out = os.path.join(work, 'mlo'); os.makedirs(out, exist_ok=True)
size = os.path.getsize(game_file('levels.rpf'))
with open(game_file('levels.rpf'), 'rb') as f: data_start = int.from_bytes(f.read(8)[4:8], 'little')   # RPF9 data area
STEP, OVER = 4 << 30, 32 << 20
starts = list(range(0, size, STEP))
def run(i):
    s = max(starts[i], data_start)
    lim = min(STEP + OVER, size - s)
    with open(os.path.join(out, f'w{i}.log'), 'w') as log:
        subprocess.run([sys.executable, '-I', os.path.join(os.path.dirname(os.path.abspath(__file__)), 'mlo_extract.py'),
                        str(s), str(lim), os.path.join(out, f'w{i}.jsonl')], stdout=log, stderr=subprocess.STDOUT, check=True)
with ThreadPoolExecutor(jobs) as ex: list(ex.map(run, range(len(starts))))
mlo, inst = {}, {}
for f in glob.glob(os.path.join(out, 'w*.jsonl')):
    for l in open(f):
        d = json.loads(l)
        if d['t'] == 'mlo':
            if d['name'] not in mlo or len(d['ents']) > len(mlo[d['name']]['ents']): mlo[d['name']] = d
        else:
            inst[(d['archetype'],) + tuple(round(x, 1) for x in d['position'])] = d
json.dump({'mlo': mlo, 'inst': list(inst.values())}, open(os.path.join(out, 'mlo.json'), 'w'))
print(f'interior archetypes {len(mlo)}, placements {len(inst)}, with archetype {sum(1 for d in inst.values() if d["archetype"] in mlo)}, '
      f'entities {sum(len(d["ents"]) for d in mlo.values())}')
