# Credits

Kestrel is free software under the GNU General Public License v3.0 or later
(`GPL-3.0-or-later`, see [LICENSE](LICENSE)). It is a fork of **larp**, the
Xbox Series compatibility layer derived from **VIctory**.

## Upstream

- **larp** by CNF and contributors (`GPL-3.0-or-later`): PE loader, HLE,
  D3D12 GPU layer and the RDNA2-to-DXIL shader translator Kestrel is built on.
- **VIctory** by Marvisak and contributors (`GPL-3.0`): the codebase larp
  derives from.

## Atlas Package

Credit to **ciips** for Atlas and the Atlas Package contributors.

**Includes Atlas Package (Atlas, Mid-Layer, Loom) — GPL-3.0-or-later**

Copyright (c) 2026 Atlas Package Contributors. Kept under GPL-3.0 section 7(b);
the package's notice is in [NOTICE](NOTICE).

What Kestrel 1.3.9 takes from the Atlas Package v2.2, ported to Kestrel's own
code (not copied file by file):

- Shader options `LARP_LOOP_EXIT` and `LARP_JOIN_EDGES`
  (`crates/larp-shader/src/emit/lower.rs`, `bitcode.rs`, `shader.rs`, `mod.rs`).
  The package took them from cool_fox (6becc5fc2, 1e316adbe; homie amd-test
  ca64b8f7f).
- The Atlas tables and offline tools (`tools/atlas/`).
- The Atlas position-based pipeline loader and Mid-Layer texture tracking and budgeting.
- Loom recording, upload, barrier and ray-tracing optimizations, and the C47/C64/C65B shader passes from VIKit.

The Atlas Package itself credits larp, VIctory, DropItLikeItsHot, Darner,
vodka, bandaid, VIKit and Leonida's format documentation; see
`tools/atlas/CREDITS-atlas.md`.

## 1.3.10 shader work

Credit to **SASKOMANDO and SAS Launcher** for the native 16-bit shader work.

Adapted from [SASKOMANDO / SAS-CNF-LARP-LAUNCHER v1.6](https://github.com/SASKOMANDO/SAS-CNF-LARP-LAUNCHER/commit/7b378f4f93f2fd2abb27aed43a79cadbcb437e7a)
under GPL-3.0. That release credits larpcity, SousaTrashBin, Gimzzy and thanos-larp.
Changes include native half arithmetic, DXIL handling, optimizer updates, byte
permutations, indexed register reads and tests. Kestrel retains the Atlas AMD
loop and edge controls and D2 mask, adds separate launcher controls and
uses a distinct cache key for the device's effective native half capability.

## Music and player

YouTube streams remain hosted by their respective publishers. Artist credits appear in the queue. Microsoft WebView2 SDK redistributable notices accompany the installed launcher.
