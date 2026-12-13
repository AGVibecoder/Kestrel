//! Startup-only admission control. Unlike the upstream optional retention
//! guard (#2469, #4499), compile-all must drain even on a small page file.
//! Use the current system limit, including growth Windows has actually
//! granted. Never assume uncommitted disk space will become available.
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use windows_sys::Win32::System::ProcessStatus::{K32GetPerformanceInfo, PERFORMANCE_INFORMATION};

const GIB: u64 = 1 << 30;
static LIMITED: AtomicBool = AtomicBool::new(false);
static SAMPLE: Mutex<()> = Mutex::new(());
static COMPLETIONS: AtomicU64 = AtomicU64::new(0);

fn next_limit(limited: bool, free: u64) -> bool {
    free < if limited { 6 * GIB } else { 4 * GIB }
}

pub(super) fn limited() -> bool {
    LIMITED.load(Relaxed)
}

pub(super) fn completed() -> bool {
    // Only counted preload completions advance this cadence.
    (COMPLETIONS.fetch_add(1, Relaxed) + 1) % 256 == 0
}

pub(super) fn refresh() -> bool {
    let Ok(_lock) = SAMPLE.try_lock() else { return false };
    let mut info = PERFORMANCE_INFORMATION {
        cb: size_of::<PERFORMANCE_INFORMATION>() as u32,
        ..Default::default()
    };
    // SAFETY: the buffer matches the supplied size.
    let ok = unsafe { K32GetPerformanceInfo(&mut info, info.cb) };
    if ok == 0 || info.PageSize == 0 {
        return false;
    }
    let bytes = info.CommitLimit.saturating_sub(info.CommitTotal).saturating_mul(info.PageSize) as u64;
    let before = limited();
    let after = next_limit(before, bytes);
    if before != after {
        LIMITED.store(after, Relaxed);
        tracing::info!(headroom_mib = bytes >> 20, limited = after, "pipeline startup commit pressure changed");
    }
    before && !after
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovers_without_flapping() {
        let mut limited = false;
        for (mib, expected) in [(4096, false), (4095, true), (0, true), (4096, true), (6143, true), (6144, false), (5000, false)] {
            limited = next_limit(limited, mib << 20);
            assert_eq!(limited, expected);
        }
    }
}
