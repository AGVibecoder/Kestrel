//! CPU-write / GPU-read storage backed by a CPU-visible local VRAM pool.
//! The CPU mapping and GPU resource address denote the same allocation.
//! The game's original CPU pointers are never replaced. Fences and lifetimes
//! continue to be owned by the command list or the staging allocator.
use crate::{host::Host, hostmem::Pool};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use windows::Win32::Graphics::Direct3D12::*;

fn usable(amd: bool, local: u64, upload: bool, requested: bool) -> bool {
    requested && amd && local >= (19 << 30) && upload
}
pub(crate) fn enabled(host: &Host) -> bool {
    static ACTIVE: OnceLock<bool> = OnceLock::new();
    *ACTIVE.get_or_init(|| {
        if !crate::perf_flags::gpu_memory()
            || std::env::var("KESTREL_VRAM_POOL").as_deref() == Ok("0")
        {
            return false;
        }
        // SAFETY: immutable adapter query and a correctly sized Options16 structure.
        let local = host.local_bytes();
        let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS16::default();
        let upload = unsafe {
            host.device.CheckFeatureSupport(
                D3D12_FEATURE_D3D12_OPTIONS16,
                (&raw mut options).cast(),
                std::mem::size_of_val(&options) as u32,
            )
        }
        .is_ok()
            && options.GPUUploadHeapSupported.as_bool();
        let on = usable(host.is_amd(), local, upload, true);
        tracing::info!(
            on,
            local_mib = local >> 20,
            upload,
            "Kestrel CPU-visible VRAM pool"
        );
        on
    })
}
static STATS: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];
pub(crate) fn placed(bytes: u64) {
    STATS[0].fetch_add(bytes, Relaxed);
    STATS[1].fetch_max(STATS[0].load(Relaxed), Relaxed);
}
pub(crate) fn released(bytes: u64) {
    STATS[0].fetch_sub(bytes, Relaxed);
}
pub(crate) fn fits(bytes: u64) -> bool {
    // Pool growth only. Reusing an existing free piece costs no new budget.
    if crate::cardmem::figures().is_some() && crate::cardmem::may_place(bytes) {
        true
    } else {
        STATS[6].fetch_add(1, Relaxed);
        false
    }
}

pub(crate) fn map(host: &Host, pool: Pool, size: u64) -> Option<(ID3D12Resource, *mut u8)> {
    map_as(host, pool, size, false)
}

pub(crate) fn direct(host: &Host) -> bool {
    static DIRECT: OnceLock<bool> = OnceLock::new();
    enabled(host)
        && !cfg!(feature = "diagnostics")
        && *DIRECT.get_or_init(|| std::env::var("KESTREL_DIRECT_FIRST").as_deref() != Ok("0"))
}

pub(crate) fn map_as(
    host: &Host,
    pool: Pool,
    size: u64,
    uav: bool,
) -> Option<(ID3D12Resource, *mut u8)> {
    if !enabled(host) || size == 0 {
        return None;
    }
    let piece = crate::heaps::buffer(
        &host.device,
        crate::heaps::Kind::VisibleCard,
        pool,
        size,
        D3D12_RESOURCE_STATE_COMMON,
        if uav {
            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS
        } else {
            D3D12_RESOURCE_FLAG_NONE
        },
    );
    let pair = if let Some(buffer) = piece {
        let mut data = std::ptr::null_mut();
        let reads = D3D12_RANGE { Begin: 0, End: 0 };
        // SAFETY: the live placed resource is CPU-visible and only written.
        if unsafe { buffer.Map(0, Some(&reads), Some(&mut data)) }.is_ok() && !data.is_null() {
            Some((buffer, data.cast::<u8>()))
        } else {
            None
        }
    } else if size > crate::heaps::VISIBLE_LIMIT && fits(size) {
        host.card_mapped_buffer_as(pool, size, uav)
    } else {
        None
    };
    if pair.is_some() {
        STATS[2].fetch_add(1, Relaxed);
        STATS[3].fetch_add(size, Relaxed);
    } else {
        STATS[4].fetch_add(1, Relaxed);
        STATS[5].fetch_add(size, Relaxed);
    }
    pair
}
static DIRECT_COUNTS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

pub(crate) fn initialized(bytes: u64, heap: bool) {
    let idx = if heap { 2 } else { 0 };
    DIRECT_COUNTS[idx].fetch_add(1, Relaxed);
    DIRECT_COUNTS[idx + 1].fetch_add(bytes, Relaxed);
}

// CPU mapping valid only during initial publication. A second attempt must
// fall back to the ordered copy queue, even if the buffer is still mapped.
#[derive(Default)]
pub(crate) struct Initial(std::sync::atomic::AtomicPtr<u8>);
impl Initial {
    pub(crate) fn new(mapping: *mut u8) -> Self {
        Self(std::sync::atomic::AtomicPtr::new(mapping))
    }
    pub(crate) fn claim(&self) -> Option<std::ptr::NonNull<u8>> {
        std::ptr::NonNull::new(
            self.0
                .swap(std::ptr::null_mut(), std::sync::atomic::Ordering::AcqRel),
        )
    }
}
pub(crate) fn report() {
    crate::gpu8::report();
    crate::gpu9::report();
    crate::gpu10::report();
    let [objects, obytes, heaps, hbytes] = DIRECT_COUNTS.each_ref().map(|n| n.load(Relaxed));
    if objects + heaps > 0 {
        tracing::info!(
            objects,
            objects_kib = obytes >> 10,
            heaps,
            heaps_kib = hbytes >> 10,
            "Kestrel direct VRAM initializations (cumulative)"
        );
    }
    let [live, peak, placed, bytes, fallbacks, other, blocked] =
        STATS.each_ref().map(|n| n.load(Relaxed));
    if placed + fallbacks > 0 {
        tracing::info!(
            live_pool_mib = live >> 20,
            peak_pool_mib = peak >> 20,
            placed,
            requested_local_kib = bytes >> 10,
            fallbacks,
            fallback_kib = other >> 10,
            budget_denials = blocked,
            "Kestrel VRAM pool (requests cumulative)"
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn single_publication() {
        let mut b = [0u8; 16];
        let ptr = b.as_mut_ptr();
        let initial = Initial::new(ptr);
        let count = AtomicU64::new(0);
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    if initial.claim().is_some() {
                        count.fetch_add(1, Relaxed);
                    }
                });
            }
        });
        assert_eq!(count.load(Relaxed), 1);
        assert!(initial.claim().is_none());
        assert!(Initial::default().claim().is_none());
    }
    #[test]
    fn gating() {
        assert!(usable(true, 24 << 30, true, true));
        assert!(usable(true, 20 << 30, true, true));
        for (amd, gb, upload, request) in [
            (true, 12, true, true),
            (false, 24, true, true),
            (true, 24, false, true),
            (true, 24, true, false),
        ] {
            assert!(!usable(amd, gb << 30, upload, request));
        }
    }
}
