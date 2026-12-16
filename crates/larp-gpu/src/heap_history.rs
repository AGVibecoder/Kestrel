//! Keep startup and the hot per-binding checks limited to their original window.
//! Only the per-frame heap snapshot can ask for more records after world entry.
use std::sync::atomic::{AtomicBool, Ordering};
static WORLD: AtomicBool = AtomicBool::new(false);
const LONG: usize = 1 << 14;

pub(crate) fn presented() {
    if super::heap_slots::enabled() && std::env::var("KESTREL_HEAP_HISTORY").as_deref() != Ok("0") {
        WORLD.store(true, Ordering::Release);
        tracing::info!(
            events = LONG,
            "Kestrel expanded heap history after world entry"
        );
    }
}
pub(crate) fn limit(normal: usize) -> usize {
    if WORLD.load(Ordering::Acquire) {
        LONG.max(normal)
    } else {
        normal
    }
}

// The per-draw lookup never walks more records than before. Long bursts
// are retained exclusively for resolving which heap slots need revisiting.
pub(crate) fn recent(stamp: u64, newest: u64, cap: usize) -> bool {
    newest.saturating_sub(stamp) <= cap as u64
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_lookup_remains_bounded() {
        assert!(recent(9, 4105, 4096));
        assert!(!recent(8, 4105, 4096));
        assert!(recent(4106, 4105, 4096));
    }
    #[test]
    fn old_changes_are_conservative_during_growth() {
        let mut q = std::collections::VecDeque::new();
        for n in 1..=24000u64 {
            let capacity = if n <= 8000 { 4096 } else { LONG };
            if q.len() == capacity {
                q.pop_front();
            }
            q.push_back((n, n));
            if n == 8001 {
                assert!(window(&q, 0, n, |c| c.0, |c| c.1).is_none());
                assert_eq!(window(&q, 3904, n, |c| c.0, |c| c.1).unwrap().len(), 4097);
            }
        }
        let v = window(&q, 12110, 24000, |c| c.0, |c| c.1).unwrap();
        assert_eq!(v.len(), 11890);
        assert_eq!(v.last(), Some(&12111));
        assert!(!recent(12110, 24000, 4096));
        assert!(window(&q, 7615, 24000, |c| c.0, |c| c.1).is_none());
    }
}

// The change log appends exactly once per sequence number under their lock.
// Jump directly to the snapshot end even if producers have moved on.
// Validate bounds before indexing. A lost event requests a full rescan.
pub(crate) fn window<T, U>(
    log: &std::collections::VecDeque<T>,
    after: u64,
    upto: u64,
    seq: impl Fn(&T) -> u64,
    project: impl Fn(&T) -> U,
) -> Option<Vec<U>> {
    if upto <= after {
        return Some(Vec::new());
    }
    let first = seq(log.front()?);
    let start = usize::try_from((after + 1).checked_sub(first)?).ok()?;
    let end = usize::try_from(upto.checked_sub(first)?)
        .ok()?
        .checked_add(1)?;
    if end > log.len() || seq(&log[start]) != after + 1 || seq(&log[end - 1]) != upto {
        return None;
    }
    Some(log.range(start..end).rev().map(project).collect())
}
#[cfg(test)]
mod snapshot_tests {
    use super::*;
    #[test]
    fn retained_window_is_exact_across_wrap_and_delayed_readers() {
        let mut log = std::collections::VecDeque::with_capacity(8);
        for i in 1u64..=13 {
            if log.len() == 8 {
                log.pop_front();
            }
            log.push_back((i, i * 3));
        }
        let read = |a, b| window(&log, a, b, |c| c.0, |c| c.1);
        assert_eq!(read(5, 13), Some(vec![39, 36, 33, 30, 27, 24, 21, 18]));
        assert_eq!(read(6, 9), Some(vec![27, 24, 21]));
        assert_eq!(read(12, 13), Some(vec![39]));
        assert_eq!(read(4, 13), None);
        assert_eq!(read(5, 14), None);
        assert_eq!(read(0, 0), Some(vec![]));
        assert_eq!(read(u64::MAX, u64::MAX), Some(vec![]));
    }
}
