//! Environment-variable feature flags for GPU CPU-overhead optimizations.
//! Flags from 1.3.5 default to ON (`<FLAG>=0` to disable); newer 1.3.6+
//! speculative flags default to OFF (`<FLAG>=1` to enable).

use std::sync::OnceLock;

#[inline]
pub(crate) fn env_bool(cell: &OnceLock<bool>, var: &str, label: &str) -> bool {
    *cell.get_or_init(|| {
        let on = std::env::var_os(var)
            .is_none_or(|v| v != "0" && !v.eq_ignore_ascii_case("off"));
        tracing::info!(on, "perf: {label} ({var})");
        on
    })
}

#[inline]
pub(crate) fn env_bool_off(cell: &OnceLock<bool>, var: &str, label: &str) -> bool {
    *cell.get_or_init(|| {
        let on = std::env::var_os(var)
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("on"));
        tracing::info!(on, "perf: {label} ({var})");
        on
    })
}

#[inline]
pub(crate) fn fast_heap_tables() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_FAST_HEAP_TABLES", "fast heap table cache")
}

#[inline]
pub(crate) fn opt_copy_batch() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_OPT_COPY_BATCH", "copy-upload batching & coalescing")
}

#[inline]
pub(crate) fn opt_view_mirror() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_OPT_VIEW_MIRROR", "descriptor view mirror fast path")
}

#[inline]
pub(crate) fn opt_list_reuse() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_OPT_LIST_REUSE", "command-list reset/recycle fast path")
}

#[inline]
pub(crate) fn opt_release_held() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(
        &ON,
        "LARP_OPT_RELEASE_HELD",
        "non-blocking release_held + bounded COM reaper",
    )
}

// ---- Atlas Package v2.2 (GPL-3.0-or-later), Loom: CPU-side recording and upload work (draw.rs, host.rs).

/// Atlas Package v2.2 (GPL-3.0-or-later), Loom C51D: per-host-list
/// fixed-function state cache (viewports, scissors, blend factor, stencil
/// ref, depth bounds) skipping redundant D3D12 calls.
#[inline]
pub(crate) fn fixed_state_cache() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_FIXED_STATE_CACHE", "Loom C51D fixed-function D3D12 state cache")
}

/// Atlas Package v2.2 (GPL-3.0-or-later), Loom C48: per-host-list cache of
/// the vertex/index buffer views set, skipping identical `IASetVertexBuffers`
/// / `IASetIndexBuffer` calls. (The package has no switch for it: always on.)
#[inline]
pub(crate) fn host_ia_cache() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_HOST_IA_CACHE", "Loom C48 host IA buffer view cache")
}

/// Atlas Package v2.2 (GPL-3.0-or-later), Loom C59B: only the changed
/// sub-range of a root constant block is pushed. (The package gates it with
/// `LARP_ROOT_SIG_DEDUP`, whose C59A dedup is not ported: a switch of its own.)
#[inline]
pub(crate) fn delta_root_constants() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_DELTA_ROOT_CONSTANTS", "Loom C59B delta root constants")
}

/// Atlas Package v2.2 (GPL-3.0-or-later), Loom C52: zero-count draws,
/// dispatches and indirect executions return before any bind or barrier.
/// (The package has no switch for it: always on.)
#[inline]
pub(crate) fn empty_work_skip() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_EMPTY_WORK_SKIP", "Loom C52 zero-count work early exit")
}

/// Atlas Package v2.2 (GPL-3.0-or-later), Loom C61: per-`State` 2-way
/// set-associative descriptor-table entry cache (`draw.rs` `State::stand`).
#[inline]
pub(crate) fn entry_cache() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_ENTRY_CACHE", "Loom C61 cross-slot descriptor entry record cache")
}

/// Atlas Package v2.2 (GPL-3.0-or-later), Loom C54/C60: size-bucketed pool
/// of mapped upload buffers, given back when the GPU is done with them.
#[inline]
pub(crate) fn upload_pool() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_UPLOAD_POOL", "Loom C54/C60 pooled upload buffer reuse")
}

/// Atlas Package v2.2 (GPL-3.0-or-later), Loom C63: the graphics prelude
/// lists of a submission (`object_send`, `mips_send`, `texture_drain`) go in
/// one `ExecuteCommandLists` (or ahead of the title's own lists).
#[inline]
pub(crate) fn wddm_batch() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_WDDM_BATCH", "Loom C63 WDDM ExecuteCommandLists prelude batching")
}

/// Atlas Package v2.2 (GPL-3.0-or-later), Loom C49: in-lane staging
/// coalescing and painted, disjoint fed-heap copies on the copy queue.
#[inline]
pub(crate) fn dma_copy_coalesce() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_DMA_COPY_COALESCE", "Loom C49 DMA copy-queue paint & staging coalescer")
}

// ---- end of the Loom CPU-side recording and upload switches.

#[inline]
pub(crate) fn opt_direct_copy() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("LARP_OPT_DIRECT_COPY")
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("on"));
        tracing::info!(on, "perf: inline direct graphics-queue CopyBufferRegion (LARP_OPT_DIRECT_COPY)");
        on
    })
}

#[inline]
pub(crate) fn opt_scatter_upload() -> bool {
    if crate::gpu8::active() { return true; }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("LARP_OPT_SCATTER_UPLOAD")
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("on"));
        tracing::info!(on, "perf: GPU compute scatter uploader (LARP_OPT_SCATTER_UPLOAD)");
        on
    })
}

#[inline]
pub(crate) fn gpu_memory() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("KESTREL_GPU_MEMORY")
            .is_none_or(|v| v == "1" || v.eq_ignore_ascii_case("on"));
        tracing::info!(on, "Kestrel GPU.11 direct geometry and indexed texture batches");
        on
    })
}

#[inline]
pub(crate) fn opt_gpu_upload_staging() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("LARP_OPT_GPU_UPLOAD_STAGING")
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("on"));
        tracing::info!(on, "perf: GPU_UPLOAD staging arenas (LARP_OPT_GPU_UPLOAD_STAGING)");
        on
    })
}

#[inline]
pub(crate) fn opt_heap_coalesce() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(
        &ON,
        "LARP_OPT_HEAP_COALESCE",
        "deferred coalesced fed-heap SDMA uploads",
    )
}

#[inline]
pub(crate) fn heap_coalesce_gap() -> usize {
    static GAP: OnceLock<usize> = OnceLock::new();
    *GAP.get_or_init(|| {
        let gap = std::env::var("LARP_OPT_HEAP_COALESCE_GAP")
            .ok()
            .and_then(|v| v.trim().parse::<usize>().ok())
            .unwrap_or(4096);
        tracing::info!(gap, "perf: fed-heap coalesce gap bytes (LARP_OPT_HEAP_COALESCE_GAP)");
        gap
    })
}

#[inline]
pub(crate) fn opt_bufobj_diff() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(
        &ON,
        "LARP_OPT_BUFOBJ_DIFF",
        "dirty-chunk diffing for GPU-read-only buffer object uploads",
    )
}

#[inline]
pub(crate) fn opt_early_copy() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool_off(
        &ON,
        "LARP_OPT_EARLY_COPY",
        "single-pass early copy-queue kick at submission start",
    )
}

#[inline]
pub(crate) fn opt_pre_copy() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool_off(
        &ON,
        "LARP_OPT_PRE_COPY",
        "async pre-submission copy-queue kick when staged uploads reach threshold",
    )
}

#[inline]
pub(crate) fn pre_copy_threshold() -> usize {
    static BYTES: OnceLock<usize> = OnceLock::new();
    *BYTES.get_or_init(|| {
        let kb = std::env::var("LARP_OPT_PRE_COPY_KB")
            .ok()
            .and_then(|v| v.trim().parse::<usize>().ok())
            .unwrap_or(4096);
        tracing::info!(kb, "perf: pre-copy threshold KiB (LARP_OPT_PRE_COPY_KB)");
        kb.saturating_mul(1024)
    })
}

#[inline]
pub(crate) fn opt_draw_fast() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool_off(
        &ON,
        "LARP_OPT_DRAW_FAST",
        "deduped descriptor seqlock reads, cached static layout shape, and PSO keep fast path",
    )
}

#[inline]
pub(crate) fn opt_barrier_dedup() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool_off(
        &ON,
        "LARP_OPT_BARRIER_DEDUP",
        "deduplicate and coalesce redundant D3D12_GLOBAL_BARRIERs per BarrierX call",
    )
}
// ---- Atlas Package v2.2 (GPL-3.0-or-later), Loom barrier / ray-tracing switches ----
// Defaults are the package code's: `env_bool` (on unless `=0`/`off`) or `env_bool_off`
// (off unless `=1`/`on`). The package's `larp\options.ini` preset turns the off ones on.

/// Loom C27 `LARP_COMPUTE_CHAIN` (off): title barriers inside a compute chain wait for compute only.
#[inline]
pub(crate) fn compute_chain() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool_off(&ON, "LARP_COMPUTE_CHAIN", "Loom C27 compute-chain SyncBefore narrowing")
}

/// Loom C32 `LARP_COMPUTE_CHAIN_TEX` (off): C27 for compute-compatible texture barriers too.
#[inline]
pub(crate) fn compute_chain_tex() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool_off(&ON, "LARP_COMPUTE_CHAIN_TEX", "Loom C32 compute-chain texture barrier narrowing")
}

/// Loom C34 `LARP_BARRIER_COALESCE` (off): back-to-back title `Barrier` calls merged into one.
#[inline]
pub(crate) fn barrier_coalesce() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool_off(&ON, "LARP_BARRIER_COALESCE", "Loom C34 title barrier coalescing")
}

/// Loom C41/C42 `LARP_SYNC_AFTER_COMPUTE` (off): pure-shading SyncAfter narrowed to compute
/// before a dispatch, the graphics sync deferred to the next draw/copy/close.
#[inline]
pub(crate) fn sync_after_compute() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool_off(&ON, "LARP_SYNC_AFTER_COMPUTE", "Loom C41/C42 split SyncAfter compute/graphics narrowing")
}

/// Loom C15 G1 `LARP_NARROW_INDIRECT` (off): execute-indirect barriers are not widened for the
/// clamp; the clamp orders its own read (`Wait::ClampBefore`).
#[inline]
pub(crate) fn narrow_indirect() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool_off(&ON, "LARP_NARROW_INDIRECT", "Loom C15 G1 narrow execute-indirect barriers")
}

/// `LARP_SCOPED_COPY_BARRIER` (off; larp-dilih 1.2.4.2): waits around buffer copies on the card
/// name the buffer stages instead of `SYNC_ALL`.
#[inline]
pub(crate) fn scoped_copy_barrier() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool_off(&ON, "LARP_SCOPED_COPY_BARRIER", "scoped buffer copy barriers")
}

/// Loom C51A/B/C `LARP_DEEP_BARRIERS` (on): deep Enhanced Barrier narrowing.
#[inline]
pub(crate) fn deep_barriers() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_DEEP_BARRIERS", "Loom C51 deep Enhanced Barrier narrowing")
}

/// Loom C56 `LARP_COPY_BATCH_BARRIERS` (on): deferred `CopyAfter`, back-to-back copies
/// collapsed into `CopyBetween`.
#[inline]
pub(crate) fn copy_batch_barriers() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_COPY_BATCH_BARRIERS", "Loom C56 consecutive copy barrier batching & deferred CopyAfter")
}

/// Loom C44 `LARP_RT_NARROW_BARRIERS` (off): Enhanced, scoped ray-tracing build barriers.
#[inline]
pub(crate) fn rt_narrow_barriers() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    rt_parallel_blas() || env_bool_off(&ON, "LARP_RT_NARROW_BARRIERS", "Loom C44 enhanced RT build barriers + narrow copy/instance barriers")
}

/// Loom C50A/C66/C67A `LARP_RT_PARALLEL_BLAS` (off; enables [`rt_narrow_barriers`]): deferred
/// post-build barriers so disjoint same-level structure batches overlap.
#[inline]
pub(crate) fn rt_parallel_blas() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool_off(&ON, "LARP_RT_PARALLEL_BLAS", "Loom C50A parallel RT BLAS build & deferred RT barriers")
}

/// Loom C53 `LARP_SMART_SPLIT` (on): resolution-aware indirect split & clamp elision.
#[inline]
pub(crate) fn smart_split() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_SMART_SPLIT", "Loom C53 resolution-aware indirect split & clamp elision")
}
#[test]
fn parallel_blas_requires_narrow_barriers() {
    assert!(!rt_parallel_blas() || rt_narrow_barriers());
    assert!(!crate::cardmem::share_pool());
}
