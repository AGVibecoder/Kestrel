//! Direct initialization of streamed geometry, with the original title pointer
//! preserved. The mapped pointer belongs to the final draw resource. Only an
//! unpublished, exclusive piece may be populated via that pointer.
use crate::host::Host;
use std::sync::{
    OnceLock,
    atomic::{AtomicU64, Ordering::Relaxed},
};
use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

const SLAB: u64 = crate::pieces::LARGE;
const LIMIT: u64 = 2 << 30;
const UNIT: u64 = 256;
static DIRECT: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static SLABS: AtomicU64 = AtomicU64::new(0);
static FALLBACK: AtomicU64 = AtomicU64::new(0);
static STAGED: AtomicU64 = AtomicU64::new(0);
static UNREADABLE: AtomicU64 = AtomicU64::new(0);
static TEX: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        crate::perf_flags::gpu_memory()
            && !cfg!(feature = "diagnostics")
            && std::env::var("KESTREL_DIRECT_GEOMETRY").as_deref() != Ok("0")
    })
}

// Bits are only set, never reset. A queued write may still be pending in a
// separate producer or copy list when a piece retires. Such units continue to
// use the original ordered queue even after recycling. Other units become
// eligible again only through the existing completed-submission free list.
pub(crate) struct Mapping {
    base: *mut u8,
    queued: Vec<u64>,
}
impl Mapping {
    fn units(offset: u64, len: u64) -> Option<std::ops::Range<u64>> {
        let end = offset.checked_add(len)?;
        (len > 0 && end <= SLAB).then(|| offset / UNIT..end.div_ceil(UNIT))
    }
    pub(crate) fn ordered(&mut self, offset: u64, len: u64) {
        if let Some(range) = Self::units(offset, len) {
            for i in range {
                self.queued[(i / 64) as usize] |= 1u64 << (i % 64);
            }
        } else {
            self.queued.fill(u64::MAX);
        }
    }
    pub(crate) fn destination(&self, offset: u64, len: u64) -> Option<*mut u8> {
        let mut units = Self::units(offset, len)?;
        if self.base.is_null()
            || offset % UNIT != 0
            || units.any(|i| self.queued[(i / 64) as usize] & (1u64 << (i % 64)) != 0)
        {
            return None;
        }
        Some(self.base.wrapping_add(offset as usize))
    }
}

pub(crate) fn allocate(host: &Host, size: u64) -> Option<(ID3D12Resource, Mapping)> {
    // Geometry slabs are long lived and slab creation is serialized by
    // pieces::State. Leave headroom for streamed textures and render targets.
    if size != SLAB
        || !enabled()
        || !crate::xtx::direct(host)
        || SLABS.load(Relaxed) >= LIMIT / SLAB
        || !crate::xtx::fits(size)
    {
        return None;
    }
    let (b, p) = host.card_mapped_buffer_as(crate::hostmem::Pool::Geometry, size, true)?;
    if p.is_null() {
        return None;
    }
    SLABS.fetch_add(1, Relaxed);
    Some((
        b,
        Mapping {
            base: p,
            queued: vec![0; (SLAB / UNIT / 64) as usize],
        },
    ))
}

/// # Safety
/// Caller owns a newly allocated unit range, with its geometry slab retained
/// through this entire call. No queue operation can publish it until return.
pub(crate) unsafe fn publish(dst: *mut u8, src: usize, len: usize) -> bool {
    // SAFETY: caller reserved this range for first publication.
    let bytes = unsafe { std::slice::from_raw_parts_mut(dst, len) };
    let ok = crate::host::read_title(src as *const u8, bytes);
    if !ok {
        bytes.fill(0);
        UNREADABLE.fetch_add(1, Relaxed);
    }
    #[cfg(target_arch = "x86_64")]
    unsafe {
        std::arch::x86_64::_mm_sfence();
    }
    if ok {
        DIRECT.fetch_add(1, Relaxed);
        BYTES.fetch_add(len as u64, Relaxed);
    }
    ok
}
pub(crate) fn staged(n: u64) {
    if enabled() {
        FALLBACK.fetch_add(1, Relaxed);
        STAGED.fetch_add(n, Relaxed);
    }
}
pub(crate) fn texture(worker: bool, n: u64) {
    let i = if worker { 0 } else { 2 };
    TEX[i].fetch_add(1, Relaxed);
    TEX[i + 1].fetch_add(n, Relaxed);
}
pub(crate) fn report() {
    if !enabled() {
        return;
    }
    let [worker, background_kib, drain, foreground_kib] = TEX.each_ref().map(|x| x.load(Relaxed));
    tracing::info!(
        slab_mib = SLABS.load(Relaxed) * (SLAB >> 20),
        initializations = DIRECT.load(Relaxed),
        direct_kib = BYTES.load(Relaxed) >> 10,
        queued = FALLBACK.load(Relaxed),
        queued_kib = STAGED.load(Relaxed) >> 10,
        failed_reads = UNREADABLE.load(Relaxed),
        worker,
        worker_kib = background_kib >> 10,
        drain,
        drain_kib = foreground_kib >> 10,
        "Kestrel GPU.11 geometry and texture totals"
    );
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_partial_overlap() {
        let mut storage = [0u8; 65536];
        let mut m = Mapping {
            base: storage.as_mut_ptr(),
            queued: vec![0; 4],
        };
        assert_eq!(
            m.destination(256, 512),
            Some(storage.as_mut_ptr().wrapping_add(256))
        );
        m.ordered(16383, 2);
        assert!(m.destination(0, 16384).is_none());
        assert!(m.destination(16384, 1).is_none());
        assert!(m.destination(16640, 256).is_some());
        assert!(m.destination(1, 1).is_none());
        assert!(m.destination(0, 0).is_none());
        assert!(m.destination(u64::MAX, 1).is_none());
        assert!(m.destination(SLAB, 1).is_none());
        m.ordered(SLAB, 1);
        assert!(m.destination(0, 1).is_none());
    }
    #[test]
    fn ordered_against_reference() {
        let mut bytes = [0u8; 65536];
        let mut m = Mapping {
            base: bytes.as_mut_ptr(),
            queued: vec![0; 4],
        };
        let mut model = [false; 256];
        for i in 0..79usize {
            let first = i * 379 % 65000;
            let len = 1 + i * 641 % 500;
            m.ordered(first as u64, len as u64);
            model[first / 256..(first + len).div_ceil(256)].fill(true);
            for j in 0..254 {
                assert_eq!(
                    m.destination((j * 256) as u64, 513).is_some(),
                    !model[j..j + 3].contains(&true)
                );
            }
        }
    }
}
