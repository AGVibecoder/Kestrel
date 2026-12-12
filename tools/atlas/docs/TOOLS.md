# Tools around the Atlas

The tables (`atlas-cells.txt`, `atlas-effects.txt`) are what larp reads. Around them are three helper tools that
make the Atlas measurable and inspectable. None of them change the game or larp; they read larp's output files and
your work dir, and everything they write stays in your work dir (it is derived from the game).

## Atlas viewer (`viewer/atlas.html`, data from `tools/atlas_viewer.py`)

A map of the whole game split into 25 m cells, each showing **exactly the pipelines the Atlas would make there**:
the same expansion larp's chunk loader does at run time (`Atlas::cell_keys`), not an estimate.

```
python -I tools/atlas_viewer.py <work> <dir with the atlas tables> [--run <work>/ogrenme/<label>-asks.tsv] [--trace <play.log>]
```

Writes `<work>/viewer/atlas-data.js` (about 10 MB) and copies `atlas.html` beside it. Open it in a browser
(`python -m http.server --directory <work>/viewer` and go to `localhost:8000/atlas.html`, or open the file
directly).

What it shows:

| Feature | What it gives you |
|---|---|
| Cells | Every 25 m cell with map objects. The fill and the number show how many pipelines the cell asks for. "Color by count" turns on a heat scale. |
| Click a cell | Its exact pipeline list: key, vertex + pixel program names, plain/skinned variant, quad variant, owning effects. Filter it, copy it as TSV. |
| Radius | The same list for every cell within 50 / 100 / 150 m (the loader's near and far rings, on foot and in a vehicle) or 300 / 400 m (what it keeps). That is the set the loader would hold at that spot. |
| Find | An effect name, a key prefix or a program name → every cell that holds it, highlighted. If nothing is found, the pipeline is not placed by the map (peds, weapons, screen passes, grass batches). |
| Largest cells | The 500 cells with the most pipelines: where a first visit costs the most to prepare. |
| Effects by area / heaviest effects | Per effect: in how many cells it appears and how many pipelines it brings. Wide and heavy effects are candidates for the general set (make once, keep). Effects in a few cells are truly local and are best made ahead by place. |
| Run overlay (`--run`, `--trace`) | A run's path (solid in a vehicle), the rings at its end, and every first use as a dot: ready, late or missed. "Run misses" lists the misses with category and reason. Click one to jump there and see what the Atlas had at that spot. |

Base map tiles come from the community map at map.gtadb.org (CC BY 4.0), loaded online. Untick them to work
offline.

## Learning log (`tools/atlas_learn.py`)

After each run, classifies every first use the run made (`chunk-asks.tsv`, written by the chunk loader):

```
python -I tools/key_owners.py <work>          (once: every key -> the effects owning its programs)
python -I tools/atlas_learn.py <work> <label> <larp cache>/pipelines/chunk-asks.tsv <dir with the atlas tables>
```

- **Kind**: ready (made ahead in time), late (asked while it was being made), not ahead (a stall), made otherwise
  (made by another path before its first use, no stall possible).
- **Category** of the owning effects: map, ped, vehicle, weapon, particle, ui, screen, water, mirror (mirror
  reflection programs), compute, unknown.
- **Inside / outside**: the player's position against every interior placement's bounding box (rotated, 1 m margin).
- **In the Atlas?** For misses: is the key in the Atlas at all, and how far was the nearest Atlas cell holding it.
  This splits the misses into "not in the Atlas" (a coverage gap), "Atlas has it beyond the ring" (ring too small
  or the item spreads wider than its placement), and "Atlas has it nearby" (timing or budget: a loader problem, not
  an Atlas problem).
- **Quad**: whether the key is a quad-mask variant.

Output: `<work>/ogrenme/<label>-asks.tsv` (every first use, classified), `<label>-summary.md` (tables by category,
place, reason) and an append to `<work>/ogrenme/kacanlar.tsv`, the misses of all runs. The keys the Atlas does not
have at all can be grouped from there (e.g. `atlas-disi-anahtarlar.tsv`: unique key, category, how often, which
runs, where, effects, programs): the list of what to teach it next.

The reason column is what turned a vague "it still stutters sometimes" into concrete work items. In test 4 the
learning log showed that the miss rate jumped after 150 s while the misses were keys the Atlas *had*, nearby. That
pointed to a loader budget bug, not an Atlas gap (fixed: see `larp/budget-fix.patch`).

## Key owners (`tools/key_owners.py`)

Every pipeline key larp knows → the effects (of all 490, not only the map's 310) whose programs it uses, by exact
container hash. Lets any key in a log ("a first use took 8 s, key 92bcebe1…") be named at once:
`grass_batch_camera_facing_wind`.

## What larp itself writes (inputs of the above)

| File | Written by | Content |
|---|---|---|
| `chunk-asks.tsv` | chunk loader | Every first use in play: time, position, vehicle, kind, lead distance and time. |
| `chunk-slow.tsv` | chunk loader | First uses whose creation took 100 ms or more: how (blob / compile), on which thread, key, programs. |
| `chunk-timeline.tsv` | `LARP_CHUNKS_ACTIVE=1` | Every 10 s: fps, position, pipelines held / used / released, ready / late / missed so far, private memory. |
| `chunk-usage.tsv` | `LARP_CHUNKS_ACTIVE=1` | Every asked pipeline: frames used, share of frames, held, released. |
| `play.log` | larp | `pipeline chunks: ahead` (what was queued, why, budget), `player` lines every 2 s, `hitch:` lines with what was made meanwhile. |

## GPU priority list (`tools/gpu_priority.py`)

Which shaders take the card's time, named and placed. Run larp with `LARP_CARD_TIMES=1` (it sums the card's time by
the programs of each draw pipeline and by compute program, a report every 5 s), then:

```
python -I tools/gpu_priority.py <work> <dir with the atlas tables> <play log> [<play log> ...] --label NAME
```

Writes `<work>/gpu/NAME-priority.md` / `.tsv`: every kind of work by ms per frame and share of the graphics queue,
with program names, owning effects and techniques (e.g. `trees_standard_wind`, `deferred2gbuff_drawskinnedmeshlets`),
keys, and on how many map cells the effect is placed. The same pixel program summed over all its pipelines is listed
apart. The list is as general as the logs: a standing bench scene ranks that scene.

## Verification route (`tools/atlas_route.py`)

The fewest places on the map that show a set of shaders, nearest first from a start point:

```
python -I tools/atlas_route.py <work> <atlas dir> --priority <work>/gpu/NAME-priority.tsv --top 40 --label gpu-top40
python -I tools/atlas_route.py <work> <atlas dir> --shader 51fa66fa22dee666 --within 2000 --label one-shader
python -I tools/atlas_route.py <work> <atlas dir> --all --label all-map-shaders
```

Targets can be the top of a priority list, effects, keys or shader hashes (as larp logs them). Targets the map does
not place (screen, lighting, UI...) are listed apart: any place shows them. Use it to measure an optimization where
its shaders are on screen, and to check a translator change visually at a short list of places instead of the whole
map. `atlas_viewer.py --route <work>/gpu/<label>-route.json` draws the stops on the map ("Route stops" list).
