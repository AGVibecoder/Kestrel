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
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("LARP_OPT_SCATTER_UPLOAD")
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("on"));
        tracing::info!(on, "perf: GPU compute scatter uploader (LARP_OPT_SCATTER_UPLOAD)");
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