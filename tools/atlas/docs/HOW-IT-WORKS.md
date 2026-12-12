# How the Atlas works

## The problem it solves

In the emulator, a stutter when the player enters a new area is not shader *compilation*: every pipeline's
translated shaders are already compiled and saved on disk (blobs). The cost is *creating* the host pipeline
object from its blob. It happens on the game's own thread at the pipeline's first draw, about 8 ms on average,
20–100 ms for some, over 2 s for the worst we saw. A room asks for dozens at once, so the frame stalls.

Warming the driver's shader cache at the menu does not help: it saves the compile, not the creation (measured,
see MEASUREMENTS.md). What works is creating pipelines ahead of their first draw on worker threads, and **keeping**
them. That is what larp's chunk loader does. Before the Atlas it could only do this for places the player had already
visited (it learned "which pipelines were used where"). The Atlas tells it the same thing for every place on the map,
computed from the game files, before anyone has been there.

## The chain

The Atlas is one chain from a map position to the emulator's pipeline keys:

```
position → placed object (archetype) → model → materials → effect → technique/pass → vertex + pixel program
         → shader container hash → larp pipeline key(s)
```

Every link is read from the game's own files; nothing is guessed from play:

| Link | Source | Tool |
|---|---|---|
| Position → archetype | map placement resources in `levels.rpf` (CEntityDef records) | Leonida `world_index.py` |
| Interiors | interior archetypes (type files) and their placements (map files) in `levels.rpf` | `mlo_extract.py`, `mlo_scan.py` |
| Archetype → model → materials | model resources (`#dr` drawables, `#ft` fragments) | `matdump` (C#) |
| Material → effect name | material's effect hash = joaat(effect name); names are strings in `shaders.rpf` | `effect_names.py` |
| Effect → techniques → programs | effect descriptors in `shaders.rpf` (decoded, below) | `passes.py` |
| Program → container hash | blake3 of each program's DXBC in `shaders.rpf` | `passes.py`, `key_owners.py` |
| Container hashes → larp key | larp's own key code over its pipeline cache | `keydump.rs` (test build) |

### Effect descriptors (decoded for this work)

- Program record: `<u8 len><name>\0 <u8 kind> <u32 stored> <u32 0x0DDCE7> <u32 stored> <u32 size>`, then raw
  deflate DXBC. The real stage comes from the DXBC (Leonida `shader_carve.py`).
- After the effect's name: `<u32 ?> <u32 n> n×<u32> <u32 m> m×<u32>`. List 0 = the vertex-side programs (vs + ms),
  list 1 = pixel programs, both as indices in archive order.
- Technique table (after the sampler states): `<u32 n>` then n × (`u16` name offset, bit 15 set on most skinned
  names; `u8` group; `u8` pass count).
- Then `<u32 r>`, 14 bytes, and r × 24-byte pass records:
  `<u16 marker> <u16 binding block offset> <4 render-state bytes> 00 <k> <vs> <ps> <8×00> <u32 flags>`.
  vs/ps are 1-based indices into list 0 / list 1 (0 = none, e.g. a shadow cascade pass has no pixel program).
- Then per-pass binding blocks (~68 bytes) and the technique name pool (`\0depthonly_drawmeshlets\0…`).
- Technique i owns its pass-count records in order; technique 0's record is folded into the header.

Result: 301 of 310 map effects, 12,201 techniques; technique names agree with program names in 99.8 % of checks.

### The key finding that makes it exact

Each effect has its **own byte-different copy** of every program it uses, even when the program name is shared
(`MS_VS_CascadeShadows_draw` exists 167 times). The blake3 of a program's DXBC equals the container hash larp keys
its shaders by. So a larp pipeline key maps to exactly one (effect, technique) with no guessing: 21,899 keys tied to
map effects, 78 % of them to a single effect. Earlier attempts by program name or graphics state could not separate
them; the container can.

### Variants

- Model kind decides skinned vs. plain passes: plain drawables (`#dr` without bones) only draw non-skinned techniques;
  fragments and boned drawables use both (94 % agreement in play data).
- Quad-mask variants (larp makes a second pipeline with a quad mask for some draws) share their base key's programs;
  each goes with its base key.

### Interiors (MLO)

Interior furniture is not in the map's placement lists: an interior archetype holds its entities in local
coordinates, and the map places the archetype.

- `09cc28be` (592 B) = interior placement in map files: the CEntityDef layout (archetypeName +68, position +56,
  rotation quaternion +16) plus interior fields.
- `10506455` (544 B) = interior archetype in type files: name hash +120, bbMin +64, bbMax +76, arrays from +192
  (entities, rooms, portals, entity sets `d6a799f9`).
- Array = `<u64 ref> <u16 count> <u16 capacity>`; ref = block index (1-based, low 12 bits) | byte offset << 20.
  Read refs as u64 (as u32, entities past the 28th are lost). Entities are reached through the pointer block
  (`00000007`).
- World position = placement position + rotate(placement rotation, local position). Interior placements store their
  rotation as is; plain map entities store the conjugate (all 1,613 exterior shells at an interior's position agree).
- All entity sets are included (their mission state is unknown offline).

2,565 placements, 1,706 interior archetypes, 540,665 entities → 2.1 M placed interior entities.

## The tables larp reads

`tools/atlas_cells.py` writes two text files into larp's pipeline cache folder:

- `atlas-effects.txt`: `e <effect id> <p|s> <key>`: every exact pipeline key of an effect's plain (`p`) or skinned
  (`s`) passes, quad variants included. 301 effects, 22,110 keys.
- `atlas-cells.txt`: `c <cx> <cy> <all ids|-> <plain ids|->`: per 25 m cell, the effects of the objects placed there.
  `all` = effects of fragments and boned drawables (both variants), `plain` = effects only on plain drawables
  (non-skinned variant only). 133,953 cells, 5.6 MB.

A pre-written "cell → keys" library is not possible (about 1 billion entries, ~45 GB, because common effects pull in
thousands of keys each); the two compact tables are expanded at run time for the cells around the player.

## At run time (larp)

Every so often the chunk loader reads the player position, takes the Atlas cells in the near and far rings, expands
them to pipeline keys, and hands the keys not made yet to its workers (near ring first). Pipelines made ahead are kept
until the player is 300 m (400 m in a vehicle) away. A pipeline not tied to a place (asked for at the start of the
world, used in most frames, seen far apart) goes into a general set made at the menu and never released.

## What the Atlas does not cover

Things the map does not place: peds, vehicles, weapons, particles, UI (Scaleform), screen and lighting passes
(`weathering`, tiled lighting, mirrors), and mirror reflection passes of peds/vehicles. Interiors placed by scripts
(not in the map files) and interiors whose door is far from the interior itself are not known either.

## Learning log

`tools/atlas_learn.py` classifies every first use of a run (`chunk-asks.tsv`): ready / late / not ahead / made
otherwise; category of the owning effects (map, ped, vehicle, weapon, particle, ui, screen, water, mirror, compute);
quad; whether the key is in the Atlas and how far the nearest Atlas cell holding it was; whether the player stood
inside an interior. Misses accumulate in `ogrenme/kacanlar.tsv` across runs, so each round shows what to add next.
