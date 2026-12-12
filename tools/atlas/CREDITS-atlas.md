# Credits & Attribution

## Atlas Package (This Repository)

**Atlas Package** (`Atlas` + `Mid-Layer` + `Loom`) is a modular three-layer
performance architecture designed for **`larp`-based Xbox Series X|S emulation
engines** (including `larp` and `larp-dilih`), licensed under
**GNU GPL v3.0 or later (`GPL-3.0-or-later`)**.

Under **GNU GPL v3.0 Section 7(b)** (see [NOTICE](NOTICE)), any derivative
build, fork, or engine that incorporates Atlas, Mid-Layer, or Loom code must
preserve this notice and include clear attribution to the **Atlas Package** in
its `CREDITS.md` and documentation.

---

## Upstream Projects, References & Inspiration

- **`larp`** by **CNF** (`GPL-3.0-or-later`) — core Xbox Series X|S PE loader,
  HLE, D3D12 GPU layer, and RDNA2-to-DXIL shader translator.
- **`VIctory`** by **Marvisak** and contributors (`GPL-3.0`) — foundational
  codebase from which `larp` derives.
- **`DropItLikeItsHot` (DILIH)** (`GPL-3.0-or-later`) — shader translation
  levers (`LARP_MINMAX_NONZERO`, `LARP_BFE_NATIVE`, `LARP_BARRIER_UAV`,
  `LARP_F16_NATIVE`), launcher framework, and asset-policy checks.
- **`Darner`** (cafe's commits, `GPL-3.0`) — `LARP_LEGACY_NEUTRAL`,
  `LARP_MOVREL_WATERFALL`, and shader optimization research.
- **`vodka`** (`skuza-oss/vodka`) — research reference and ideas for RT,
  pipeline, and GPU execution optimization.
- **`bandaid`** (`dsvk/bandaid`) — research reference and ideas for runtime,
  barrier, and memory optimization.
- **`VIKit`** (`jaylikesbunda/VIKit`, `GPL-3.0`) — barrier subsumption
  (`d50d6df8`) adapted into Loom C46 and exact D2 DXIL lifting passes
  (`325b14fe` + `e99aa590`) integrated behind `LARP_SHADER_D2=1` (C47).
- **`Leonida`** (`ItsNotRexed/Leonida`) — offline format documentation and
  analysis tooling used for verification (no game data included).

See [LICENSE](LICENSE) for the full GNU General Public License v3.0 text.
