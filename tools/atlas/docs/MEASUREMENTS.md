# Measurements

PC: Ryzen 5 7600X (6 cores / 12 threads), RTX 4070 12 GB, 32 GB DDR5, Windows 11. Game run as Series S, 1920x1080,
DLAA, frame generation 2x. "First use" = the first time in a run a draw asks for a pipeline. "Ready" = it was already
made ahead when asked. "Made otherwise" (made by another path before its first use, no stall possible) and compute
pipelines are counted apart.

## Offline chain

| Link | Result |
|---|---|
| Map placements | 1,667,459 objects (Leonida's own count: 1,670,442) |
| Models | 343,327, 0 decode errors; 99.96 % of placed objects resolve to a model |
| Material effect names | 312 of 312 (`effect_names.py`) |
| Effect descriptors decoded | 301 of 310 map effects, 12,201 techniques, 99.8 % name agreement |
| Program container hashes | 23,619 programs, 0 errors; all known pipeline keys (3,410 of 3,410) matched |
| Keys tied to a map effect | 21,899 exact (78 % to a single effect); 22,110 with quad variants |
| Interiors | 2,565 placements, all with an archetype; 1,706 archetypes; 540,665 entities |

## Why warming was not enough (2026-12-08)

The first attempt warmed the driver's shader cache at the menu with the Atlas key list (create once, release).
Same route, spawn point → Jason's house: **the stutter did not change**. In play 2,041 first uses were *created* on the
game thread (average 8 ms, 154 of them 20–100 ms), and none of them were compiled (`compiled=0`). The two slowest
(117 ms, 102 ms) were in the Atlas list and had been warmed. The prediction was right, the mechanism was wrong: the
driver cache saves the compile, not the creation. → Atlas feeds the chunk loader instead (create ahead, keep).

## Test 1: library-less Atlas, no interiors (2026-12-08)

`LARP_CHUNKS_ATLAS=only`, nothing learned from earlier runs. Spawn point → Jason's house, on foot and by car.

- First uses that could have been made ahead: 2,677. **Ready: 97.4 %** (2,607), not ahead 68, late 2.
  The best learned-library result on a known route was 97 %.
- Pipelines created on demand on the game thread during play: **48** (warming test: 2,041; best library run: 144).
- Same road compared with library runs (vehicle windows within 60 m of the shared path):

| Run | Ready first uses on that road | Frame p99 | Longest frame |
|---|---|---|---|
| Atlas, library-less | 94 % (89/95, 10 s window); 94 % (235/249, 30 s window) | 50 ms | 73 ms |
| Library, learning (B1) | 0 % (0/87) | 50 ms | 54 ms |
| Library, best (B2) | 92 % (91/99) | 60 ms | 76 ms |
| Library, v3 rules (C) | 63 % (139/221 + 14 late) | 53 ms | 64 ms |

  No frame of 150 ms or more on that road in any run.
- The hitches at the spawn point (832/165/155/370/181 ms) had 0 first uses and 0 pipeline waits: world start
  (menu → on foot, DLSS feature, frame generation start, audio), not pipelines.

## Test 2: with interiors (2026-12-08, ~400 s)

Five interiors entered: a fast-food restaurant, a tattoo shop, a gun shop, a house, and the player's house.

| | Ready | Missed | Rate |
|---|---|---|---|
| Inside interiors | 290 | 114 | 71.8 % |
| Outside | 2,327 | 56 | 97.7 % |
| Total | 2,617 | 170 | 93.9 % |

- Interior furniture: **0 misses** (test 1: 1 inside the player's house).
- Missed inside: one screen effect (`weathering`, 64 keys asked at once on entering the restaurant, a 178 ms hitch),
  mirror reflection passes 36, peds 5, weapons 4, unknown owner 5.
- Missed outside: map objects 16 (mostly quad-mask variants, not in the Atlas then), unknown owner 18, peds 10,
  weapons 6, particles 2, UI 2, screen 2.
- Hitches in play: 13 of 150 ms or more, only 3 with pipelines being made at the time (warming test: 8 of 12; pipelines
  made during hitches 72 vs. 894). The worst, **2,306 ms, was one quad-mask pipeline** created from its blob in
  2,278 ms. No hitch of 150 ms or more from 140 s to the end (about 4.5 minutes, including interiors).

## After test 2 (offline check, not yet played)

- Quad-mask variants added (399 keys). Of the 48 quad misses of both tests, 42 are now in the Atlas (test 1: 20 → 2,
  test 2: 28 → 4). The 2,306 ms key is in a cell 8 m from where it was asked.
- Next by impact: `weathering` into the general set (would lift the inside rate to about 87 %), then mirror variants
  of peds and vehicles in rooms with mirrors.

## Test 4: long drive, budget bug found (2026-12-08, ~4 min)

Library-less again, mostly a long drive north in a vehicle.

- Overall 94.9 % ready (2,486 of 2,619). But **before 150 s 96.7 %, after 150 s 75 %**.
- Cause (found with the learning log: after 150 s the misses were keys the Atlas *had*, near the player): the chunk
  loader's budget (`LARP_CHUNKS_MAX`, 14,000) counted every key ever handed to the workers, and a key left the count
  only when a pipeline that had been *asked for* was released. Keys queued and never made, keys made and never asked
  for, and keys already waiting in the low-priority listed queue (counted, never moved up) stayed forever. The count
  hit 14,000 at 150 s and nothing new was queued for the rest of the drive (made ahead: 3,619 → 3,629 in the last
  minute). Test 2 had the same stop at 13,892.
- Fix (`larp/budget-fix.patch`): keys handed over and never asked for are taken off the queue (or released if made)
  once they are out of the keep range and no Atlas / library cell in range still wants them, and leave the budget;
  keys waiting in the listed queue move up to the near/far ring.
- **Measured after the fix (test 6, normal play, ~4.5 min with short drives):** 99.5 % ready (2,394 ready, 4 late,
  9 missed); 14,680 pipelines made ahead (test 4: 3,629), 2,065 dropped out of range; pipelines created on the game
  thread in play: 14, the longest 19.6 ms; no first use of 100 ms or more. Hitches of 150 ms or more only at world
  start, with no pipeline work. Process memory (commit) unchanged against an earlier Atlas run (23.0 vs 22.9 GB).
  Not the same route as test 4: a long drive with the fix is still to be measured.
- The worst stall (8,072 ms) was one pipeline not in the Atlas: a grass batch pipeline
  (`grass_batch_camera_facing_wind`), created from its blob on the game thread in 8,032 ms. Grass batches are not
  map entity placements. A second 4,000 ms hitch right after it had no pipeline work (cause unknown).
- Misses by reason: not in the Atlas 66, Atlas has it beyond the ring 34, Atlas has it nearby (budget) 24, quad 7.

## Not measured yet

- CPU cost of the workers making pipelines ahead (one 25 s sample: larp at 70 % of 12 threads, too short to compare).
- Memory held by pipelines made ahead (about 2,100 graphics pipelines held, process private memory 10.6–11.4 GB;
  per-pipeline size unknown).
- Whether turning the menu warming off saves menu time and memory without bringing stutter back.
