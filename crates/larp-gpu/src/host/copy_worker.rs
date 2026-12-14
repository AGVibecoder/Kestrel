//! A second COPY allocator for large disjoint batches. Submission and fence
//! ownership stay on the original thread. No borrowed slices cross the channel.
use super::*;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

struct Range {
    dst: ID3D12Resource,
    src: ID3D12Resource,
    at: u64,
    offset: u64,
    len: u64,
    class: CopyClass,
}

type ResultList = Option<(Small, [u64; 2 * COPY_CLASSES])>;
type Work = (Vec<Range>, SyncSender<ResultList>);

fn record(ranges: Vec<Range>) -> ResultList {
    let (lease, list) = host()?.copy_list()?;
    let mut counts = [0; 2 * COPY_CLASSES];
    for r in ranges {
        // SAFETY: this worker owns a fresh lease. The submitting thread keeps
        // all source/destination objects alive through the submission fence.
        unsafe { list.CopyBufferRegion(&r.dst, r.at, &r.src, r.offset, r.len) };
        counts[2 * r.class as usize] += 1;
        counts[2 * r.class as usize + 1] += r.len;
    }
    // SAFETY: only this thread records the list.
    if let Err(e) = unsafe { list.Close() } {
        fail(format_args!("copy worker could not close list ({e})"));
    }
    Some(((lease, list), counts))
}

pub(super) fn split(
    run: &[usize],
    copies: &[CopyRef<'_>],
) -> Option<(usize, Receiver<ResultList>)> {
    if run.len() < 512 {
        return None;
    }
    static TX: OnceLock<Option<SyncSender<Work>>> = OnceLock::new();
    let tx = TX
        .get_or_init(|| {
            if std::env::var("KESTREL_PARALLEL_COPY").as_deref() == Ok("0") {
                return None;
            }
            let (tx, rx) = sync_channel::<Work>(1);
            std::thread::Builder::new()
                .name("kestrel-copy".into())
                .spawn(move || {
                    while let Ok((ranges, reply)) = rx.recv() {
                        let _ = reply.send(record(ranges));
                    }
                })
                .ok()?;
            Some(tx)
        })
        .as_ref()?;
    let at = run.len() / 2;
    let mut ranges: Vec<Range> = Vec::with_capacity(run.len() - at);
    for &i in &run[at..] {
        let c = &copies[i];
        if let Some(last) = ranges.last_mut()
            && last.class as usize == c.class as usize
            && last.dst.as_raw() == c.to.as_raw()
            && last.src.as_raw() == c.from.as_raw()
            && last.at + last.len == c.at
            && last.offset + last.len == c.offset
        {
            last.len += c.len;
        } else {
            ranges.push(Range {
                dst: c.to.clone(),
                src: c.from.clone(),
                at: c.at,
                offset: c.offset,
                len: c.len,
                class: c.class,
            });
        }
    }
    if ranges.len() < 128 {
        return None;
    }
    let (reply, rx) = sync_channel(1);
    tx.try_send((ranges, reply)).ok()?;
    Some((at, rx))
}

pub(super) fn replenish(idx: usize, cap: u64) {
    if cap > 4 << 20 || UPLOAD_POOL_BYTES.load(Ordering::Relaxed) >= UPLOAD_POOL_CAP_BYTES / 2 {
        return;
    }
    static TX: OnceLock<Option<SyncSender<(usize, u64)>>> = OnceLock::new();
    if let Some(tx) = TX.get_or_init(|| {
        if std::env::var("KESTREL_REFILL").as_deref() == Ok("0") {
            return None;
        }
        let (tx, rx) = sync_channel::<(usize, u64)>(2);
        std::thread::Builder::new()
            .name("kestrel-refill".into())
            .spawn(move || {
                while let Ok((idx, cap)) = rx.recv() {
                    if UPLOAD_POOL_BYTES.load(Ordering::Relaxed) >= UPLOAD_POOL_CAP_BYTES / 2 {
                        continue;
                    }
                    let bucket = &UPLOAD_POOL_BUCKETS_LOCK[UPLOAD_KIND_UPLOAD][idx];
                    if !bucket.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
                        continue;
                    }
                    if let Some((buf, ptr)) =
                        host().and_then(|h| h.upload_buffer(Pool::Upload, cap))
                    {
                        return_pooled_upload(buf, ptr as usize, cap, UPLOAD_KIND_UPLOAD);
                        static FIRST: std::sync::Once = std::sync::Once::new();
                        FIRST.call_once(|| tracing::info!(cap, "Kestrel background upload refill"));
                    }
                }
            })
            .ok()?;
        Some(tx)
    }) {
        let _ = tx.try_send((idx, cap));
    }
}

#[test]
fn upload_order() {
    assert_eq!(
        copy_runs(&[(1, 0, 4), (1, 4, 8), (1, 14, 2)]),
        vec![vec![0, 1, 2]]
    );
    assert_eq!(copy_runs(&[(1, 0, 8), (1, 4, 8)]), vec![vec![0], vec![1]]);
    assert_eq!(copy_runs(&[(1, 4, 4), (1, 0, 8)]), vec![vec![1]]);
}

#[test]
fn copy_batches_match_serial_last_writer() {
    let mut seed = 891u32;
    let mut random = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed >> 10
    };
    for n in 0..192 {
        let mut assign = [[None; 80]; 4];
        let copies: Vec<_> = (0..n).map(|i| {
            let buffer = (random() % 4) as usize;
            let at = (random() % 64) as usize;
            let len = (1 + random() % 16) as usize;
            assign[buffer][at..at + len].fill(Some(i));
            (buffer, at as u64, len as u64)
        }).collect();
        let mut actual = [[None; 80]; 4];
        for run in copy_runs(&copies) {
            let mut used = [[false; 80]; 4];
            for i in run {
                let (buffer, start, len) = copies[i];
                let r = start as usize..(start + len) as usize;
                assert!(!used[buffer][r.clone()].contains(&true));
                used[buffer][r.clone()].fill(true);
                actual[buffer][r].fill(Some(i));
            }
        }
        assert_eq!(actual, assign);
    }
}
