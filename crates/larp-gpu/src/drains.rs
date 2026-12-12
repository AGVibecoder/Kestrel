//! `LARP_DRAIN_COUNT=1` (off by default): what may drain the card, counted
//! and said every 5 s per frame (`gpu drains:`), for checking the Loom barrier
//! work (Atlas Package v2.2 (GPL-3.0-or-later), Loom C15 telemetry, cut down to
//! the barrier counters Kestrel has):
//!
//! - the title's `Barrier` calls and their global / texture entries, the
//!   title's waits for earlier work (`full_waits`), the layer's own waits
//!   (before / between / after copies on the card, before / after the clamp);
//! - entries widened for the clamp (`barriers_widened`: 0 with
//!   `LARP_NARROW_INDIRECT=1`), entries narrowed by the compute chain (C27/C32),
//!   title calls merged (C34), SyncAfter entries narrowed before dispatches
//!   (`sync_after_narrowed`, C41/C42/C51A/C67B);
//! - the C56 copy barriers collapsed, the C53 clamps elided and split parts
//!   trimmed, and the ray-tracing batch line (C65A/C67A `rt_blas`).
//!
//! The package's troubleshooting: with its preset `barriers_widened` and
//! `full_waits` are 0 and `sync_after_narrowed` is well above 0; 0 there means
//! the `flush` / `flush_for_dispatch` path is bypassed.
//!
//! Off, nothing changes but one relaxed load per counted call.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LARP_DRAIN_COUNT").is_ok_and(|v| matches!(v.trim(), "1" | "on"));
        if on {
            tracing::info!("gpu drains: counting barriers (LARP_DRAIN_COUNT=1), a line every 5 s");
        }
        on
    })
}

pub(crate) const TITLE_CALLS: usize = 0;
pub(crate) const TITLE_GLOBALS: usize = 1;
pub(crate) const TITLE_TEXTURES: usize = 2;
pub(crate) const FULL: usize = 3;
pub(crate) const COPY_BEFORE: usize = 4;
pub(crate) const COPY_BETWEEN: usize = 5;
pub(crate) const COPY_AFTER: usize = 6;
pub(crate) const CLAMP_BEFORE: usize = 7;
pub(crate) const CLAMP_AFTER: usize = 8;
pub(crate) const ORDERING_INDIRECT: usize = 9;
pub(crate) const WIDENED: usize = 10;
pub(crate) const CHAIN_NARROWED_CALLS: usize = 11;
pub(crate) const CHAIN_NARROWED_ENTRIES: usize = 12;
pub(crate) const BARRIERS_COALESCED: usize = 13;
pub(crate) const SYNC_AFTER_NARROWED: usize = 14;
pub(crate) const BARRIERS_ANY_ACCESS: usize = 15;
pub(crate) const TEXTURES_REFINED: usize = 16;
const N: usize = 17;
const NAMES: [&str; N] = [
    "title_barrier_calls",
    "title_globals",
    "title_textures",
    "full_waits",
    "copy_before",
    "copy_between",
    "copy_after",
    "clamp_before",
    "clamp_after",
    "barriers_ordering_indirect",
    "barriers_widened",
    "chain_narrowed_calls",
    "chain_narrowed_entries",
    "barriers_coalesced",
    "sync_after_narrowed",
    "barriers_any_access",
    "textures_refined",
];

static COUNTS: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];

/// Counts `n` of `what` (one of the constants above) when [`on`].
#[inline]
pub(crate) fn add(what: usize, n: u64) {
    if on() {
        COUNTS[what].fetch_add(n, Relaxed);
        maybe_report();
    }
}

/// The line every 5 s, from whichever thread counts first after the time is up.
#[cold]
fn maybe_report() {
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    /// Milliseconds since `START` of the next line; the frame at the last.
    static NEXT: AtomicU64 = AtomicU64::new(5000);
    static FRAME: AtomicU64 = AtomicU64::new(u64::MAX);
    let start = START.get_or_init(std::time::Instant::now);
    let now = start.elapsed().as_millis() as u64;
    let next = NEXT.load(Relaxed);
    if now < next || NEXT.compare_exchange(next, now + 5000, Relaxed, Relaxed).is_err() {
        return;
    }
    let frame = crate::frame::current();
    let before = FRAME.swap(frame, Relaxed);
    if before == u64::MAX {
        // (the first period: no frame count to divide by yet)
        COUNTS.iter().for_each(|c| c.store(0, Relaxed));
        return;
    }
    let frames = frame.saturating_sub(before).max(1) as f64;
    let mut parts: Vec<String> =
        (0..N).map(|i| format!("{} {:.1}", NAMES[i], COUNTS[i].swap(0, Relaxed) as f64 / frames)).collect();
    parts.push(format!("copy_batch_collapsed {:.1}", crate::barriers::take_copy_batch_collapsed() as f64 / frames));
    let [elided, trimmed] = crate::indirect::take_smart_split_stats();
    parts.push(format!(
        "smart_split clamps_elided {:.1} empty_parts_trimmed {:.1}",
        elided as f64 / frames,
        trimmed as f64 / frames
    ));
    let rt = crate::rt::take_blas_stats();
    let f = |i: usize| rt[i] as f64 / frames;
    parts.push(format!(
        "rt_blas builds {:.1} updates {:.1} tops {:.1} rehyd {:.1} blas_par {:.1} tlas_par {:.1} miss_first {:.1} \
         miss_bar {:.1} miss_ovl {:.1} miss_post {:.1}",
        f(0),
        f(1),
        f(2),
        f(3),
        f(4),
        f(9),
        f(5),
        f(6),
        f(7),
        f(8)
    ));
    tracing::info!(frames = frames as u64, "gpu drains: per frame [{}]", parts.join(", "));
}
