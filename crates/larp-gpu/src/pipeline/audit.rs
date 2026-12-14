use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

static STARTED: AtomicBool = AtomicBool::new(false);
static LOADS: AtomicU64 = AtomicU64::new(0);
static COMPILES: AtomicU64 = AtomicU64::new(0);
static FAILED: AtomicU64 = AtomicU64::new(0);

pub(super) fn begin(keep: bool, variants: u32) {
    // Identify the exact test binary for local regression checks, not authentication.
    let engine_crc = std::env::current_exe()
        .and_then(std::fs::read)
        .map(|bytes| zlib_rs::crc32::crc32(0, &bytes))
        .unwrap_or(0);
    tracing::info!(keep, variants, engine_crc, "kestrel pipeline audit begin");
    STARTED.store(true, Ordering::Release);
}

pub(super) fn report(phase: &str) {
    if STARTED.load(Ordering::Acquire) {
        tracing::info!(
            phase,
            loads = LOADS.load(Ordering::Relaxed),
            compiles = COMPILES.load(Ordering::Relaxed),
            failed = FAILED.load(Ordering::Relaxed),
            "kestrel pipeline totals"
        );
    }
}

// Instrument each driver call, including refused blobs followed by recompilation.
// The queue counter includes work that hasn't reached the driver yet.
pub(super) fn measure<T, E>(
    name: &str,
    kind: &str,
    cached: bool,
    call: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    if !STARTED.load(Ordering::Acquire) {
        static WATCH: std::sync::LazyLock<Vec<String>> = std::sync::LazyLock::new(|| {
            std::env::var("KESTREL_TRACE_PRELOAD")
                .unwrap_or_default()
                .split(',')
                .filter(|s| s.len() == 32)
                .map(str::to_owned)
                .collect()
        });
        let result = call();
        if WATCH.iter().any(|target| target == name) {
            tracing::info!(
                name,
                kind,
                cached,
                ok = result.is_ok(),
                "kestrel watched preload"
            );
        }
        return result;
    }
    let started = Instant::now();
    let result = call();
    let elapsed_us = started.elapsed().as_micros() as u64;
    let counter = if result.is_err() {
        &FAILED
    } else if cached {
        &LOADS
    } else {
        &COMPILES
    };
    counter.fetch_add(1, Ordering::Relaxed);
    tracing::info!(
        name,
        kind,
        cached,
        ok = result.is_ok(),
        elapsed_us,
        frame = crate::frame::current(),
        "kestrel runtime pipeline"
    );
    result
}
