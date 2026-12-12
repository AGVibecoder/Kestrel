# Atlas Package — Integration Notes, Newly Discovered Pipelines & Verified Pitfalls

This document summarizes operational behavior and real hardware pitfalls discovered across **80 verified A/B runs (`R1–R80`)** on RTX 4070 12 GB + Ryzen 5 7600X (Xbox Series S & Series X profiles, 1080p DLAA, Fat LTO + `x86-64-v3`).

---

## 1. Newly Discovered Pipelines & Memory Lifecycle

- **Automatic Learning (`L11` Auto-Learn, `tools/atlas_autolearn.py`):**
  - Dynamic non-map pipelines (special vehicles, peds, weather/VFX, cutscenes) not present in static 25 m map or MLO interior tables compile on first use and are logged in `cache/pipelines/chunk-asks.tsv` (`not_ahead` / `late`).
  - On exit, `after-run.ps1` automatically folds them into `cache/pipelines/chunk-general.txt` so the next launch warms them during `larp precompile --if-needed` — preventing repeat hitches.
- **Pipeline Eviction & RAM/VRAM Safety (`chunks.rs:656–744`):**
  - D3D12 PSOs live primarily in **system RAM** (`private_gb`), not GPU VRAM (VRAM is governed by Mid-Layer `mips.rs` `C37 + C40`, holding steady at `8.65–9.85 GiB` on 12 GB GPUs).
  - Out-of-range unused pre-compiled pipelines (`drop_ahead`) and idle graphics pipelines (`release_idle`) are automatically released when leaving `RELEASE_FOOT_M` / `RELEASE_CAR_M` (e.g., `1,156` dropped in 160 s in `R69`), then restored instantly from disk blobs on return.
  - **System RAM sizing:** `LARP_CHUNKS_MAX=14000` stabilizes around `~13–14 GiB` process private RAM (ideal for 32 GB+ PCs); on **16 GB RAM** systems, keep the default `LARP_CHUNKS_MAX=8000`.
- **Automatic Root Signature Deduplication (`Loom C59A`, `LARP_ROOT_SIG_DEDUP=1`):**
  - Every newly discovered pipeline hashes its exact serialized D3D12 `root_sig: Vec<u8>` against `ROOT_SIG_CACHE` (`RwLock<HashMap>`).
  - Measured in **`R80`**: **`100,575`** pipeline creations collapsed into **`747` unique `ID3D12RootSignature` objects (`99,828` shared hits — `99.26%` dedup!)**, cutting `>=6000`-draw CPU `prep` by **`-0.70 ms`** (`6.20 → 5.50 ms`, `6000–7500` `prep` **`4.30 ms`**).

---

## 2. Verified Integration Pitfalls & A/B Test Results

When integrating Atlas, Mid-Layer, or Loom into any `larp`-based engine, watch out for these empirically verified traps:

| Pitfall / Feature | Measured Test Result | Root Cause & Recommended Fix |
|---|---|---|
| **Native Dual-Queue Async Compute on PC D3D12** (`LARP_SUBRENDER_WORKERS=5`) | **`R75` (Series S):** `-3.5` to `-4.7 FPS`, `gpu_95` `87.4% → 24.6%`<br>**`R79` (Series X):** **`-4.0` to `-5.6 FPS`**, `gpu_95` **`80.9% → 13.6%`**, `p99` `65.1 ms` | `queues::COMPUTE` is a 2nd `DIRECT` queue (WDDM time-slices on NVIDIA), splitting `10` submits/f into `39.2` submits/f with `overlap = 0.0` (`title` + `shared` waits). **Fix:** Keep `6+` recording threads or set `LARP_ONE_QUEUE=1` on 4-core CPUs (see [loom-series-x-note.md](loom-series-x-note.md)). |
| **Compute-Only Lists + `SyncAfter` Narrowing** (`barriers.rs`) | D3D12 validation fault on `Close()` if unguarded | Arming `deferred_gfx` on `D3D12_COMMAND_LIST_TYPE_COMPUTE` emits invalid `SYNC_ALL_SHADING` on `Close()`. **Fix:** Always guard with `list.list.GetType() == D3D12_COMMAND_LIST_TYPE_COMPUTE` (`flush_dispatch_slow`). |
| **`LARP_COPY_SCATTER=1` + `LARP_SEND_AS_PREPARED=1`** | Regressed `p99` (`48.5 → 56.3 ms`) and driving (`-3.9 FPS`) on a 98%-busy GPU | Compute-shader scatter competes for SMs on a GPU-bound card. **Fix:** Keep `copy_scatter = off` and use **Loom C49 (`LARP_DMA_COPY_COALESCE=1`)** on the hardware DMA copy queue (0 SM contention, `p99` `47.2 ms`). |
| **`LARP_RT_STRUCT_CACHE=1` & `LARP_RT_FAST_TRACE=1`** | `0.00%` cache hit rate; `FAST_TRACE` regressed driving (`26.9 → 22.5 FPS`, `+460 MiB` VRAM) | 100% of BLAS rehydrates live in GPU-owned memory; `FAST_TRACE` increases build cost. **Fix:** Keep both off; use **Loom C44** (`LARP_RT_NARROW_BARRIERS=1`) + **C50A** (`LARP_RT_PARALLEL_BLAS=1`, `+1.0 FPS`). |
| **Mid-Layer Mip-Tier Eviction Order** (`C40` vs `C43`) | Flipping `first = 1` before `first = 0` regressed re-reads **`282 → 528 / 1k`** | Evicting mid-mips before 4K mips thrash-reloads medium LODs. **Fix:** Keep strict `0 → 1 → 2 → 3` eviction (`C40`: **65× fewer `first = 3` re-reads**, **-85% to -93%** total re-reads). |
| **DLSS / Ray Reconstruction Fog Striping** (`dlss.rs`, `fsr.rs`) | Visible dither stripes on moving fog/particles | Dropping the title's FSR reactive mask (`desc + 0xD8`) causes DLSS temporal history blending over dithered fog. **Fix:** Pass reactive mask into `DLSS.Input.Bias.Current.Color.Mask` with safe state transitions. |
| **Shader Translator Math Switches** (`R60`) | `+1.2 FPS` bundled, but introduced square/block visual artifacts | `minmax_plain` / `mad_fma` alter FP NaN/clamp precision on specific shaders. **Fix:** Keep off by default unless isolated per-switch; use **Shader D2 (`LARP_SHADER_D2=1`, `C47`)**, which is 100% visually clean. |
| **Upload Buffer Pool (`C54`) & VRS Cache (`C57`) Concurrency** | **`R72` (`C54`):** `-88.2%` upload allocs (`4,641 → 547 / min`), `100%` hit rate<br>**`R76` (`C57`):** 0 overhead on Series S, `10/10` tests | Never recycle an upload buffer before the submission fence completes (always return inside `Deferred::clear()`). Never share VRS downsample cache hits across different `HostList::id()`s (parallel recording threads can submit out of order); always gate on `(list_id, HostTexture::write_epoch)`. |
| **Shader CFG vs Float-Approx Switches (`R84–R86`)** | **`R84` (`loop_exit + join_edges`):** `-0.5` to `-0.7 ms` GPU, **0 flicker**<br>**`R85` (`pass_guard_in_heap_shifts`):** `+0.3` to `+1.05 ms` slower<br>**`R86` (`mad_fma + rcp_fast`):** no GPU gain + character flicker | Keep `loop_exit = on` + `join_edges = on` (CFG-only, zero visual risk). Do **not** enable `pass_guard_in_heap_shifts` (diamond CFG splits hurt NVIDIA occupancy/scheduling) and keep `mad_fma = off`, `rcp_fast = off`, `minmax_plain = off` (cause character/shadow flicker). |

---

## 3. Troubleshooting Unexpected GPU Frame Time Increases (`+3` to `+6 ms`)

If integrating Atlas, Mid-Layer, or Loom into another `larp`-derived fork adds **`+3` to `+6 ms`** of GPU frame time, check these five verified causes first:

| Likely Cause | Measured GPU Impact | How to Verify & Fix |
|---|---|---|
| **1. Dual-Queue Native Async Compute Left Active** | **`+4` to `+6 ms`** (`-4.0` to `-5.6 FPS`, `gpu_95` `80.9% → 13.6%`, verified in `R75`/`R79`) | Check `compute_queue submits` in `gpu drains: per frame` (`drain_count = on`). It must be **`0.0`**. Use `6+` subrender workers or `LARP_ONE_QUEUE=1` on PC D3D12 (see [loom-series-x-note.md](loom-series-x-note.md)). |
| **2. Diagnostic Instrumentation Left Enabled** | **`+2.5` to `+4 ms`** (verified in `R83`) | Ensure `card_times = off`, `submit_times = off`, `barrier_tags = off`, and `cpu_sample = off` during FPS/GPU-ms benchmarks (`LARP_CARD_TIMES=1` inserts thousands of GPU timestamp queries per frame). |
| **3. Rejected Experimental Flags Enabled** | **`+4` to `+5 ms`** (`-3.9` to `-4.4 FPS`, verified in A/B) | Ensure `LARP_RT_FAST_TRACE=0`, `LARP_COPY_SCATTER=0`, and `LARP_SEND_AS_PREPARED=0` remain **OFF**. |
| **4. `barriers.rs` Merge Conflict / Double Flush / Widening** | **`+3` to `+5 ms`** (per-frame GPU pipeline drains) | Check `gpu drains: per frame`: `barriers_widened` must be **`0.0`**, `full_waits` must be **`0.0`**, and `sync_after_narrowed` should be **`1,200–1,460+`**. If `barriers_widened > 0` or `sync_after_narrowed == 0`, Loom's `flush` / `flush_for_dispatch` path was bypassed or double-flushed during merge. |
| **5. Background Driver Compilation (`d3d12_background = on`) or Missing Precompile** | **`+2` to `+4 ms`** (`between lists` gaps + `56+ CPU-ms/f` in `nvgpucomp64.dll`) | Run `larp precompile --if-needed` with `chunk-general.txt` before gameplay, set `d3d12_background = off`, and cap `LARP_CHUNKS_MAX=8000` on 16 GB RAM hosts so background PSO compilation does not contend with active rendering. |

### 10-Second Diagnostic Check (`drain_count = on` → `play.log`)
Inspect the latest `gpu drains: per frame [...]` line in `play.log`:
- `compute_queue submits` → must be **`0.0`**
- `barriers_widened` & `full_waits` → both must be **`0.0`**
- `sync_after_narrowed` → expected **`1,200–1,467 / frame`** (`0` means Loom barrier narrowing is not active)

