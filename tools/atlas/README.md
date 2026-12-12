# Atlas Package v2.2 in Kestrel

Includes Atlas Package (Atlas, Mid-Layer, Loom) — GPL-3.0-or-later. See `NOTICE` and `CREDITS-atlas.md`
here, and `CREDITS.md` / `NOTICE` at the root of the tree.

## In the engine (Kestrel 1.3.9)

| Switch | Default | Where |
|---|---|---|
| `LARP_LOOP_EXIT` | on for AMD cards, off elsewhere; `1` / `0` force it | `crates/larp-shader/src/emit/lower.rs` (`folded_latch`) |
| `LARP_JOIN_EDGES` | on for AMD cards, off elsewhere; `1` / `0` force it | `crates/larp-shader/src/emit/bitcode.rs` (`skip_empty_edges`) |
| `LARP_ONE_QUEUE` | off (Kestrel's own switch; the launcher now has a toggle for it) | `crates/larp-gpu/src/queues.rs` |

Both shader switches are part of the shader cache key, so changing them translates the shaders again once.

Not taken: `LARP_MINMAX_PLAIN`, `LARP_MAD_FMA`, `LARP_RCP_FAST` (the package keeps them off: character and
shadow flicker, and their code is not in the package), and `pass_guard_in_heap_shifts` (part of Shader D2,
slower in the package's tests).

## In this folder

- `tables/`: the Atlas tables (hash-only: 25 m cells, effects, textures, the general pipeline set). They are
  read by the Atlas chunk loader, which Kestrel does not have yet.
- `tools/`: the package's offline Python tools (standard library, plus `blake3` for two of them). Run them with
  `python -I`. `atlas_autolearn.py` folds a run's `chunk-asks.tsv` into `chunk-general.txt`; it needs the chunk
  loader's output.
- `viewer/atlas.html`, `docs/`: the package's viewer and notes. Every measurement in them was taken on an
  RTX 4070, not on an AMD card.
