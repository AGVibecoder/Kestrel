//! Submission-local lookups and low-frequency CPU measurements.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

const LINEAR: usize = 16;

static LIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// Never opt into the new path based on elapsed time or pipeline count.
// Wait until the game has actually presented its world frames.
pub(crate) fn presented() {
    if crate::perf_flags::gpu_memory()
        && std::env::var("KESTREL_TEXTURE_BATCH").as_deref() != Ok("0")
    {
        LIVE.store(true, std::sync::atomic::Ordering::Release);
        tracing::info!("Kestrel GPU.11 texture batching active after world entry");
    }
}
pub(crate) fn active() -> bool {
    LIVE.load(std::sync::atomic::Ordering::Acquire)
}

#[derive(Default)]
pub(crate) struct BatchIndex(HashMap<usize, usize>);

impl BatchIndex {
    // The caller retains the owning Arc of each key until the end of this batch.
    // Always use insertion order for the actual barrier and copy operations.
    pub(crate) fn resolve<T>(
        &mut self,
        seen: &mut Vec<T>,
        key: usize,
        id: impl Fn(&T) -> usize,
        make: impl FnOnce() -> Option<T>,
    ) -> Option<usize> {
        let n = seen.len();
        if n < LINEAR {
            if let Some(i) = seen.iter().position(|v| id(v) == key) {
                return Some(i);
            }
        } else {
            if self.0.is_empty() {
                self.0.reserve(2 * LINEAR);
                self.0
                    .extend(seen.iter().enumerate().map(|(i, v)| (id(v), i)));
            }
            if let Some(i) = self.0.get(&key) {
                return Some(*i);
            }
        }
        let v = make()?;
        debug_assert_eq!(id(&v), key);
        seen.push(v);
        if n >= LINEAR {
            self.0.insert(key, n);
        }
        Some(n)
    }
}

static SKIPS: AtomicU64 = AtomicU64::new(0);
static BATCHES: AtomicU64 = AtomicU64::new(0);
static INDEXED: AtomicU64 = AtomicU64::new(0);
static SLOW: AtomicU64 = AtomicU64::new(0);
static TIMES: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

pub(crate) fn skipped() {
    SKIPS.fetch_add(1, Relaxed);
}

pub(crate) fn sample(times: [u64; 4]) {
    for (counter, v) in TIMES.iter().zip(times) {
        counter.fetch_add(v, Relaxed);
    }
}

pub(crate) fn report() {
    let [n, mirror, lookup, refresh] = TIMES.each_ref().map(|v| v.swap(0, Relaxed));
    tracing::info!(
        skips = SKIPS.load(Relaxed),
        batches = BATCHES.load(Relaxed),
        indexed = INDEXED.load(Relaxed),
        slow = SLOW.load(Relaxed),
        samples = n,
        mirror_ns = mirror / n.max(1),
        lookup_ns = lookup / n.max(1),
        refresh_ns = refresh / n.max(1),
        "Kestrel GPU.11 texture totals and slot sample"
    );
}

pub(crate) struct TextureTime {
    start: Option<Instant>,
    marks: [u64; 6],
    pub(crate) ops: usize,
    pub(crate) textures: usize,
}

impl TextureTime {
    pub(crate) fn new() -> Self {
        Self {
            start: active().then(Instant::now),
            marks: [0; 6],
            ops: 0,
            textures: 0,
        }
    }
    pub(crate) fn enabled(&self) -> bool {
        self.start.is_some()
    }
    pub(crate) fn mark(&mut self, i: usize) {
        if let Some(start) = self.start {
            self.marks[i] = start.elapsed().as_micros() as u64;
        }
    }
    pub(crate) fn finish(self, number: u64) {
        let Some(start) = self.start else { return };
        let total = start.elapsed().as_micros() as u64;
        if self.ops != 0 {
            BATCHES.fetch_add(1, Relaxed);
            if self.textures > LINEAR {
                INDEXED.fetch_add(1, Relaxed);
            }
        }
        if total < 3000 {
            return;
        }
        let slow = SLOW.fetch_add(1, Relaxed);
        if slow >= 32 && slow % 64 != 0 {
            return;
        }
        let [get, record, publish, remake, drain, flush] = self.marks;
        let record = record.max(get);
        let publish = publish.max(record);
        let remake = remake.max(publish);
        tracing::info!(
            number,
            frame = crate::frame::current(),
            total_us = total,
            ops = self.ops,
            textures = self.textures,
            get_us = get,
            record_us = record - get,
            publish_us = publish - record,
            remake_us = remake - publish,
            drain_us = drain - remake,
            flush_us = flush - drain,
            flip_us = total - flush,
            "Kestrel GPU.11 slow texture submission"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    #[test]
    fn cold_path_ignores_timing() {
        let mut t = TextureTime {
            start: None,
            marks: [0; 6],
            ops: 1000,
            textures: 500,
        };
        assert!(!t.enabled());
        for i in 0..6 {
            t.mark(i);
        }
        assert_eq!(t.marks, [0; 6]);
        t.finish(1);
    }
    #[test]
    fn small_and_indexed_lookups_match_first_use_order() {
        let pool: Vec<_> = (0..129).map(|_| Arc::new(7)).collect();
        let mut index = BatchIndex::default();
        let mut seen: Vec<Arc<i32>> = Vec::new();
        let mut linear: Vec<Arc<i32>> = Vec::new();
        let id = |a: &Arc<i32>| Arc::as_ptr(a) as usize;
        for i in (0..4096)
            .map(|n| (n * 23 + n / 3) % pool.len())
            .chain(0..pool.len())
        {
            let item = &pool[i];
            let old = linear.iter().position(|v| Arc::ptr_eq(v, item));
            let got = index.resolve(&mut seen, id(item), id, || {
                assert!(old.is_none());
                Some(item.clone())
            });
            let expected = old.unwrap_or_else(|| {
                linear.push(item.clone());
                linear.len() - 1
            });
            assert_eq!(got, Some(expected));
            assert_eq!(linear.len(), seen.len());
            assert!(Arc::ptr_eq(&seen[expected], item));
        }
    }
    #[test]
    fn failed_creation_does_not_consume_or_poison_a_slot() {
        let mut index = BatchIndex::default();
        let mut seen = Vec::new();
        for n in 0..LINEAR * 3 {
            assert_eq!(index.resolve(&mut seen, n, |v| *v, || None), None);
            assert_eq!(index.resolve(&mut seen, n, |v| *v, || Some(n)), Some(n));
            assert_eq!(index.resolve(&mut seen, n, |v| *v, || panic!()), Some(n));
        }
    }
}
