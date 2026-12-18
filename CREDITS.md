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

## Kestrel 2.1

- Thanontos supplied the 64-program ray tracing site tables and translation changes in larp-site-tables-64 (GPL-3.0). Kestrel integrates the tables with its runtime shader selection and cache.
- The CPU lookup caches and descriptor striping come from [SousaTrashBin/larp RC.7](https://github.com/SousaTrashBin/larp/commit/eee4742f0a3239ee71bba4c0fae8dd3316fc32b1). Descriptor striping builds on Darner 710852a and ReVIctory.
  constant-compare checks (`pointer_kind`, `Facts`) are ours. Its screen probes (0x9ac4b1d124bf5473): the next entry.
- The screen probes' walks as host ray queries (`CS_ScreenProbes_TraceRays_RayBinning_BVH_Mixed_ShaderBinning`,
  0x9ac4b1d124bf5473, three sites in `crates/larp-shader/src/emit/sites/table.rs`): after PlutoVamp/pluto-launcher
  (GPL-3.0), patch `33-rt-reflections-6d7f-and-9ac4.patch`, its table entry for that program; every offset, register,
  flag, mask and meaning checked against the program's own code and found right, and taken as it was. Corrected: its
  form, written for older machinery (pairs in place of groups, no lane-flags or scalar-candidate fields), and its
  comments, rewritten from the code. Its test and the comparison with f22a's matching walks are ours.
- The distant shadows' contact ray in `CS_RTDistantShadowTraceLeakPlugTemporalUpsample4X32_Tiled` (0xafeea48bbb9913ad,
  site 0 in `crates/larp-shader/src/emit/sites/table.rs`): after PlutoVamp/pluto-launcher (GPL-3.0), patch
  `37-rt-extra-sites-41d9-and-e8c9.patch`, its entry for that program; checked against the program and corrected where
  it was wrong (the ray's direction, which the walk keeps in scalars, and the accept-first flag). The program's other
  two sites, the other three distant-shadow programs, and the scalar ray elements and wave-stack outputs they needed
  (`emit/sites.rs`, `emit/rayquery.rs`) are ours.
- The ray-binning V-buffer's walks as host ray queries (`CS_RaytraceVBuffer_RayBinning_ShaderBinning_Mixed`,
  0x41d9434155880e8a, in `crates/larp-shader/src/emit/sites/table.rs`): after PlutoVamp/pluto-launcher (GPL-3.0), patch
  `37-rt-extra-sites-41d9-and-e8c9.patch`, its entry for that program's first two walks (their entries, exits, node
  tests, rays, view, roots, mask register, outputs, decisions and loads); checked against the program and corrected
  where it was wrong: the walks were taken as opaque (their alpha tests not run; they now run as 6d7f's do, under the
  console's own opacity test), the bodies' first instructions, the candidates' missing barycentrics, and the bottom
  structure's header +60 and the triangle's order byte, listed as the order byte and a base. Its third walk (the third
  view's, whose body keeps the nearest front face) is ours.

Kestrel 3.2 adapts radar detection, viewport and scissor mapping from [LarpCity AMD 1.3.1](https://github.com/larpcity/larp/tree/87f901788e88df0760a3dc486fed022a2755e2e5/crates/larp-gpu/src), GPL-3.0-or-later. Kestrel adds user-selected safe margins.

## Thanos

Credit to **TheDoc and the Thanos Larp (`thanos-larp` / Thanos Doomsday)** project (`GPL-3.0-or-later`) for earlier work, optimizations, and fixes referenced and adapted in earlier Kestrel builds.

## Kestrel 3.7.2

Adapted under `GPL-3.0-or-later` from **larp frontier** (cuddlyblanket) and its credited upstreams:
- **LarpCeption v2 (REA)** and **Delusion 2.0.0 (DelusionalWizard)**: incremental 4 MiB chunked ray-tracing BLAS live table (`LARP_RT_LIVE_CHUNKED`), disjoint DXR compaction copy staging (`LARP_RT_COPY_DISJOINT`), command allocator trimming (`LARP_ALLOCATOR_TRIM`), and `dstorage` `Arc<File>` handle release outside the scheduler lock.
- **larp-more-better**: ray-tracing build preference switches (`LARP_RT_FAST_BUILD`, `LARP_RT_FAST_TRACE`, `LARP_RT_STATIC_FAST_TRACE`).
- **SFL-Larp (skodar)**: plain `CreateShaderResourceView` fast-path (`LARP_BYTEVIEW_PLAIN`).
- **larp frontier**: `x86-64-v3` release code generation target.
