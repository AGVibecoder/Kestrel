//! Changes to the CPU-authoritative, GPU-read-only class. One previous image
//! per object. A failed transfer invalidates it and requires a complete retry.
//! GPU-writable and readback allocations must not use this proof of equality.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub(crate) fn enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        crate::perf_flags::gpu_memory() && std::env::var("KESTREL_RESIDENT").as_deref() != Ok("0")
    })
}

static STATS: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];
pub(crate) fn held(count: usize) {
    STATS[0].fetch_add(1, Relaxed);
    STATS[1].fetch_add(count as u64, Relaxed);
}
pub(crate) fn report() {
    crate::xtx::report();
    crate::heap_groups::report();
    if !enabled() {
        return;
    }
    let [batches, holds, compared, staged, identical, retries] =
        STATS.each_ref().map(|n| n.load(Relaxed));
    tracing::info!(
        batches,
        holds,
        checked_kib = compared >> 10,
        staged_kib = staged >> 10,
        avoided_kib = compared.saturating_sub(staged) >> 10,
        identical,
        retries,
        "Kestrel resident buffer totals"
    );
}

#[derive(Default)]
pub(crate) struct Delta {
    spans: Vec<(usize, usize)>,
    changed: usize,
}

impl Delta {
    // At most a single clean line between writes. Never join separate
    // resources, generations or submissions.
    pub(crate) fn scan(&mut self, offset: usize, old: &mut [u8], new: &[u8]) {
        assert_eq!(old.len(), new.len());
        if old == new {
            return;
        }
        for (i, (dst, src)) in old.chunks_mut(64).zip(new.chunks(64)).enumerate() {
            if dst == src {
                continue;
            }
            dst.copy_from_slice(src);
            let start = offset + i * 64;
            let end = start + src.len();
            self.changed += src.len();
            if let Some(last) = self.spans.last_mut()
                && start <= last.1 + 64
            {
                last.1 = end;
            } else {
                self.spans.push((start, end));
            }
        }
    }
    pub(crate) fn finish(mut self, len: usize) -> Vec<(usize, usize)> {
        if self.changed > 0 && (self.changed * 4 >= len * 3 || self.spans.len() > 128) {
            self.spans.clear();
            self.spans.push((0, len));
        }
        self.spans
    }
}

// CPU snapshots are valid only when all their writes have reached staging.
// A failed allocation may have enqueued a prefix. Next time overwrite all.
pub(crate) fn commit(prev: &mut Option<Vec<u8>>, ok: bool, compared: usize, sent: usize) {
    if !ok {
        *prev = None;
        STATS[5].fetch_add(1, Relaxed);
    } else if compared != 0 {
        STATS[2].fetch_add(compared as u64, Relaxed);
        STATS[3].fetch_add(sent as u64, Relaxed);
        if sent == 0 {
            STATS[4].fetch_add(1, Relaxed);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replay_covers_edges_and_fragmented_updates() {
        let mut seed = 99u32;
        for len in [1, 63, 64, 65, 191, 256, 4095, 4096, 4097, 8201, 65536] {
            let mut cpu = vec![0u8; len];
            let mut prev = cpu.clone();
            let mut gpu = prev.clone();
            for edits in [0, 1, 7, 30, 500, len] {
                for _ in 0..edits {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    cpu[seed as usize % len] ^= 0x7f;
                }
                let mut d = Delta::default();
                for (i, (old, new)) in prev.chunks_mut(4096).zip(cpu.chunks(4096)).enumerate() {
                    d.scan(i * 4096, old, new);
                }
                let spans = d.finish(len);
                if edits == 0 {
                    assert!(spans.is_empty());
                }
                assert!(spans.windows(2).all(|pair| pair[0].1 < pair[1].0));
                for (a, b) in spans {
                    gpu[a..b].copy_from_slice(&prev[a..b]);
                }
                assert_eq!(cpu, prev);
                assert_eq!(cpu, gpu);
            }
        }
    }
    #[test]
    fn failed_staging_requires_full_retry() {
        let mut prev = Some(vec![2; 128]);
        commit(&mut prev, false, 128, 64);
        assert!(prev.is_none());
    }
    #[test]
    fn sparse_edits_cross_tiles_and_clip_tail() {
        let mut prev = vec![0; 4109];
        let mut src = prev.clone();
        src[77] = 1;
        src[4094] = 2;
        src[4108] = 3;
        let mut d = Delta::default();
        d.scan(0, &mut prev[..4096], &src[..4096]);
        d.scan(4096, &mut prev[4096..], &src[4096..]);
        assert_eq!(d.finish(4109), vec![(64, 128), (4032, 4109)]);
    }
}
