//! Kestrel GPU. Keep the 64 KiB journal keys shared by overlapping mappings.
//! A mask describes ONLY the latest write generation. A mirror older than
//! the preceding write cannot use it, even if a newer mirror already did.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub(crate) const BLOCK: usize = 65536;
pub(crate) const SLICE: usize = 4096;
const ALL: u16 = u16::MAX;
const _: () = assert!(BLOCK == SLICE * u16::BITS as usize);
pub(crate) static AVOIDED: AtomicU64 = AtomicU64::new(0);

#[derive(Default, Debug, Clone, Copy)]
pub(crate) struct Stamp {
    pub(crate) latest: u64,
    prior: u64,
    dirty: u16,
}

impl Stamp {
    #[inline]
    pub(crate) fn record(&mut self, now: u64, mask: u16) {
        if now > self.latest {
            self.prior = self.latest;
            self.latest = now;
            self.dirty = mask;
        } else if now == self.latest {
            self.dirty |= mask;
        } else {
            // An out-of-order answer cannot justify a partial refresh.
            self.dirty = ALL;
        }
    }

    #[inline]
    pub(crate) fn mask(self, copied: u64, fine: bool) -> u16 {
        if copied == 0 {
            return ALL;
        }
        if self.latest <= copied {
            return 0;
        }
        if !fine || copied < self.prior {
            return ALL;
        }
        let m = self.dirty;
        // Limit write-combined store fragmentation. Merge long dense runs
        // using the same full-block path as the original renderer.
        if m == 0 || m.count_ones() > 8 || (m & !(m << 1)).count_ones() > 2 {
            ALL
        } else {
            m
        }
    }
}

#[inline]
pub(crate) fn bit(address: usize, grain: usize) -> u16 {
    if grain != SLICE || address % SLICE != 0 {
        ALL
    } else {
        1 << ((address % BLOCK) / SLICE)
    }
}

// Merge adjacent ranges, including across page boundaries. The caller
// supplies only CPU-owned gaps, and flushes before changing gaps.
#[derive(Default)]
pub(crate) struct Runs {
    pending: Option<(usize, usize)>,
    avoided: usize,
}

impl Runs {
    #[inline]
    fn push(&mut self, a: usize, b: usize, copy: &mut impl FnMut(usize, usize)) {
        if let Some((x, y)) = self.pending {
            if y == a {
                self.pending = Some((x, b));
                return;
            }
            copy(x, y);
        }
        self.pending = Some((a, b));
    }

    #[inline]
    pub(crate) fn page(
        &mut self,
        mut mask: u16,
        base: usize,
        a: usize,
        b: usize,
        copy: &mut impl FnMut(usize, usize),
    ) {
        if mask == 0 || a >= b {
            return;
        }
        if mask == ALL {
            self.push(a, b, copy);
            return;
        }
        self.avoided += b - a;
        while mask != 0 {
            let start = mask.trailing_zeros();
            let end = start + (mask >> start).trailing_ones();
            let x = a.max(base + start as usize * SLICE);
            let y = b.min(base + end as usize * SLICE);
            if x < y {
                self.avoided -= y - x;
                self.push(x, y, copy);
            }
            mask &= (u32::MAX << end) as u16;
        }
    }

    #[inline]
    pub(crate) fn finish(self, copy: &mut impl FnMut(usize, usize)) {
        if let Some((a, b)) = self.pending {
            copy(a, b);
        }
        if self.avoided != 0 {
            AVOIDED.fetch_add(self.avoided as u64, Relaxed);
        }
    }
}

/// Extra headroom only on high-budget adapters. These are ceilings, never
/// reservations. The per-allocation headroom test still applies.
pub(crate) fn ceiling(normal: u64, budget: Option<u64>) -> u64 {
    match budget {
        Some(b) if b >= (20 << 30) => normal + normal.min(2 << 30),
        _ => normal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlapping_mirrors_and_guards() {
        let mut w = Stamp::default();
        assert_eq!(w.mask(0, true), ALL);
        assert_eq!(w.mask(1, true), 0);
        w.record(3, bit(SLICE, SLICE));
        w.record(3, bit(15 * SLICE, SLICE));
        assert_eq!(w.mask(2, true), 0x8002);
        assert_eq!(w.mask(2, false), ALL);
        w.record(6, 1);
        assert_eq!(w.mask(2, true), ALL);
        assert_eq!(w.mask(3, true), 1);
        assert_eq!(w.mask(6, true), 0);
        w.record(6, ALL);
        assert_eq!(w.mask(3, true), ALL);
        assert_eq!(bit(1, SLICE), ALL);
        assert_eq!(bit(0, BLOCK), ALL);
        w.record(7, 0x5555);
        assert_eq!(w.mask(6, true), ALL);
    }

    #[test]
    fn every_mask_with_clipped_edges() {
        for mask in 0..=ALL {
            let mut r = Runs::default();
            let mut out = 0u16;
            let mut last = 0;
            let a = SLICE + 71;
            let b = BLOCK - SLICE - 33;
            let mut emit = |x: usize, y: usize| {
                assert!(x >= a && x < y && y <= b && x > last);
                last = y;
                for i in x / SLICE..=(y - 1) / SLICE {
                    out |= 1 << i;
                }
            };
            r.page(mask, 0, a, b, &mut emit);
            r.finish(&mut emit);
            assert_eq!(out, mask & 0x7ffe);
        }
    }

    #[test]
    fn two_pages_and_a_hole() {
        let mut r = Runs::default();
        let mut out = vec![];
        let mut emit = |x, y| out.push((x, y));
        r.page(0x8000, 0, 0, BLOCK, &mut emit);
        r.page(5, BLOCK, BLOCK, 2 * BLOCK, &mut emit);
        r.finish(&mut emit);
        assert_eq!(
            out,
            [
                (BLOCK - SLICE, BLOCK + SLICE),
                (BLOCK + 2 * SLICE, BLOCK + 3 * SLICE)
            ]
        );
    }

    #[test]
    fn conservative_placement() {
        assert_eq!(ceiling(4 << 30, None), 4 << 30);
        assert_eq!(ceiling(4 << 30, Some(12 << 30)), 4 << 30);
        assert_eq!(ceiling(4 << 30, Some(22 << 30)), 6 << 30);
        assert_eq!(ceiling(1 << 30, Some(22 << 30)), 2 << 30);
    }
}
