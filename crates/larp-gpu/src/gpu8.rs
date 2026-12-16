//! Track CPU work between present calls and keep GPU scatter descriptors
//! alive until the submission that consumes them has retired.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

static READY: AtomicBool = AtomicBool::new(false);
static LIVE: AtomicBool = AtomicBool::new(false);

pub(crate) fn prepare(host: &crate::host::Host) {
    if crate::perf_flags::opt_scatter_upload() {
        let _ = crate::scatter::is_ready(host);
        return;
    }
    if !crate::perf_flags::opt_copy_batch()
        || crate::perf_flags::opt_direct_copy()
        || std::env::var_os("LARP_OPT_SCATTER_UPLOAD").is_some()
        || std::env::var("KESTREL_GPU_BATCH").as_deref() == Ok("0")
        || !crate::xtx::enabled(host)
    {
        return;
    }
    let ready = crate::scatter::is_ready(host);
    READY.store(ready, Ordering::Release);
    tracing::info!(ready, "Kestrel GPU.11 scatter preflight");
}
pub(crate) fn arm() {
    if READY.load(Ordering::Acquire) {
        LIVE.store(true, Ordering::Release);
    }
}
pub(crate) fn requested() -> bool {
    LIVE.load(Ordering::Acquire)
}

#[derive(Default)]
pub(crate) struct Ring {
    head: u64,
    busy: VecDeque<(u64, u64)>,
}
impl Ring {
    // Absolute byte positions avoid ambiguous empty/full wrap states. Charge
    // alignment and the gap left by wrapping against the in-flight window.
    pub(crate) fn reserve(
        &mut self,
        bytes: usize,
        cap: usize,
        number: u64,
        done: u64,
    ) -> Option<usize> {
        if bytes == 0 || bytes > cap || number <= done {
            return None;
        }
        while self.busy.front().is_some_and(|&(n, _)| n <= done) {
            self.busy.pop_front();
        }
        if self.busy.is_empty() {
            self.head = 0;
        }
        if self.busy.back().is_some_and(|&(n, _)| n > number) {
            return None;
        }
        let cap = cap as u64;
        let mut pos = self.head;
        if cap - pos % cap < bytes as u64 {
            pos = pos.checked_add(cap - pos % cap)?;
        }
        let end = pos.checked_add(bytes as u64)?;
        if self
            .busy
            .front()
            .is_some_and(|&(_, start)| end - start > cap)
        {
            return None;
        }
        if self.busy.back().is_none_or(|&(n, _)| n != number) {
            self.busy.push_back((number, pos));
        }
        self.head = end;
        Some((pos % cap) as usize)
    }
}
static BATCH: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
pub(crate) fn counted(groups: usize, descs: usize, bytes: u64, overflow: bool) {
    for (a, v) in BATCH
        .iter()
        .zip([groups as u64, descs as u64, bytes, overflow as u64])
    {
        if v > 0 {
            a.fetch_add(v, Ordering::Relaxed);
        }
    }
}
pub(crate) fn report() {
    let [dispatches, copies, bytes, ring_full] =
        BATCH.each_ref().map(|n| n.load(Ordering::Relaxed));
    if copies + ring_full > 0 {
        tracing::info!(
            dispatches,
            copies,
            bytes,
            ring_full,
            "Kestrel GPU.11 scatter totals"
        );
    }
}

const N: usize = 10;
static COUNTS: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
#[derive(Default)]
pub(crate) struct Profile {
    tick: Option<Instant>,
    spans: [u64; N],
}
impl Profile {
    pub(crate) fn new(start: Instant) -> Self {
        Self {
            tick: crate::diag::active_timing().then_some(start),
            ..Self::default()
        }
    }
    #[inline]
    pub(crate) fn mark(&mut self, index: usize) {
        if let Some(t) = self.tick {
            let now = Instant::now();
            self.spans[index] += (now - t).as_nanos() as u64;
            self.tick = Some(now);
        }
    }
    pub(crate) fn commit(mut self, lists: usize, settled: u64) {
        if self.tick.is_none() {
            return;
        }
        self.mark(6);
        self.spans[7] = lists as u64;
        self.spans[8] = settled;
        self.spans[9] = 1;
        for (c, v) in COUNTS.iter().zip(self.spans) {
            c.fetch_add(v, Ordering::Relaxed);
        }
    }
}
#[derive(Default)]
pub(crate) struct Meter([u64; N]);
impl Meter {
    pub(crate) fn sample(&mut self, write: bool) -> String {
        let now = COUNTS.each_ref().map(|m| m.load(Ordering::Relaxed));
        let before = std::mem::replace(&mut self.0, now);
        if !write {
            return String::new();
        }
        let [
            plan,
            steps,
            flush,
            tex,
            locks,
            copy,
            card,
            lists,
            settle,
            submits,
        ] = std::array::from_fn(|i| now[i].wrapping_sub(before[i]));
        let [plan, steps, flush, tex, locks, copy, card] =
            [plan, steps, flush, tex, locks, copy, card].map(|n| n / 1000);
        format!(
            " plan_us={plan} steps_us={steps} flush_us={flush} textures_us={tex} locks_us={locks} transfers_us={copy} card_us={card} lists={lists} settle_us={settle} submissions={submits}"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wrap_cannot_overwrite_in_flight_batches() {
        let mut r = Ring::default();
        assert_eq!(r.reserve(6, 16, 1, 0), Some(0));
        assert_eq!(r.reserve(4, 16, 1, 0), Some(6));
        assert_eq!(r.reserve(4, 16, 2, 0), Some(10));
        assert_eq!(r.reserve(3, 16, 3, 0), None);
        assert_eq!(r.reserve(8, 16, 3, 1), Some(0));
        assert_eq!(r.reserve(3, 16, 3, 1), None);
        assert_eq!(r.reserve(8, 16, 4, 2), Some(8));
        assert_eq!(r.reserve(16, 16, 5, 4), Some(0));
        assert_eq!(r.reserve(17, 16, 6, 5), None);
        assert_eq!(r.reserve(1, 16, 5, 5), None);
    }
    #[test]
    fn ring_against_live_byte_owners() {
        let mut r = Ring::default();
        let mut slots = [0u64; 127];
        for i in 1..10000u64 {
            let done = i.saturating_sub(i % 8 + 1);
            for len in [((i * 37) % 57 + 1) as usize, 3, 7] {
                if let Some(start) = r.reserve(len, 127, i, done) {
                    for n in &mut slots[start..start + len] {
                        assert!(*n <= done);
                        *n = i;
                    }
                }
            }
        }
    }
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
pub(crate) fn active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}
pub(crate) fn activate() {
    ACTIVE.store(true, Ordering::Release);
    tracing::info!("Kestrel GPU.11 graphics uploads active");
}
