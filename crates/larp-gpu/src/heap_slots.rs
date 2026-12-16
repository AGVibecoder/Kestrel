//! Reverse lookup for heap slots. Most entries and watch ranges have one
//! slot. Keep it inline and allocate an ordered set only for shared keys.
use crate::host::FastMap;
use std::collections::BTreeSet;

#[derive(Default)]
pub(crate) struct Slots {
    first: Option<u32>,
    rest: BTreeSet<u32>,
}
impl Slots {
    pub(crate) fn insert(&mut self, slot: u32) {
        match self.first {
            None => self.first = Some(slot),
            Some(old) if old != slot => {
                self.rest.insert(slot);
            }
            _ => {}
        }
    }
    pub(crate) fn remove(&mut self, slot: &u32) {
        if self.first == Some(*slot) {
            self.first = self.rest.pop_first();
        } else {
            self.rest.remove(slot);
        }
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.first.is_none()
    }
    pub(crate) fn iter(&self) -> impl Iterator<Item = &u32> {
        self.first.iter().chain(self.rest.iter())
    }
    #[cfg(test)]
    pub(crate) fn contains(&self, slot: &u32) -> bool {
        self.first == Some(*slot) || self.rest.contains(slot)
    }
}

#[derive(Default)]
pub(crate) struct Entries(FastMap<u32, Slots>);
impl Entries {
    pub(crate) fn add(&mut self, key: u32, slot: u32) {
        self.0.entry(key).or_default().insert(slot);
    }
    pub(crate) fn drop_slot(&mut self, key: u32, slot: u32) {
        if let Some(set) = self.0.get_mut(&key) {
            set.remove(&slot);
            if set.is_empty() {
                self.0.remove(&key);
            }
        }
    }
    pub(crate) fn extend(&self, key: u32, out: &mut Vec<u32>) {
        if let Some(set) = self.0.get(&key) {
            out.extend(set.iter().copied());
        }
    }
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }
    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    #[cfg(test)]
    pub(crate) fn contains(&self, &(key, slot): &(u32, u32)) -> bool {
        self.0.get(&key).is_some_and(|s| s.contains(&slot))
    }
}

pub(crate) fn enabled() -> bool {
    static FAST: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FAST.get_or_init(|| {
        !cfg!(feature = "diagnostics")
            && crate::perf_flags::gpu_memory()
            && std::env::var("KESTREL_SLOT_FAST").as_deref() != Ok("0")
    })
}

// Only placed views proven to be entirely in the permanent graphics heap
// can bypass the mutable range index. Padded and overhanging views use
// the existing resolver, including its rounding and alias rules.
fn covers(base: u64, width: u64, at: u64, len: u64) -> bool {
    len != 0
        && at >= base
        && base
            .checked_add(width)
            .zip(at.checked_add(len))
            .is_some_and(|(end, read)| read <= end)
}
pub(crate) fn permanent(
    view: &crate::descriptor::View,
) -> Option<&'static std::sync::Arc<crate::shadow::Shadow>> {
    let crate::descriptor::View::Placed(_, r, d) = view else {
        return None;
    };
    if r[0] != 1 {
        return None;
    }
    let base = u64::from(d[10]) | u64::from(d[11]) << 32;
    let width = u64::from(r[4]) | u64::from(r[5]) << 32;
    let holder = crate::heapfeed::copy_holding(base, width)?;
    let (at, len) = crate::descriptor::host::buffer_range(view)?;
    covers(base, width, at, len).then_some(holder)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inline_and_shared_slots_agree_with_tree() {
        let mut entries = Entries::default();
        let mut tree = BTreeSet::new();
        let mut rng = 7u32;
        for i in 0..25000 {
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            let k = (rng >> 11) % 64;
            let s = (rng >> 19) % 128;
            if rng & 16 == 0 {
                entries.add(k, s);
                tree.insert((k, s));
            } else {
                entries.drop_slot(k, s);
                tree.remove(&(k, s));
            }
            if i % 31 == 0 {
                let mut v = vec![];
                entries.extend(k, &mut v);
                v.sort_unstable();
                assert_eq!(
                    v,
                    tree.range((k, 0)..=(k, u32::MAX))
                        .map(|&(_, s)| s)
                        .collect::<Vec<_>>()
                );
            }
        }
        for (k, s) in tree {
            entries.drop_slot(k, s);
        }
        assert!(entries.is_empty());
    }
    #[test]
    fn never_shortcut_edges_or_overflow() {
        assert!(covers(32, 64, 32, 64));
        assert!(covers(32, 64, 95, 1));
        assert!(!covers(32, 64, 31, 1));
        assert!(!covers(32, 64, 95, 2));
        assert!(!covers(32, 64, 32, 0));
        assert!(!covers(32, 64, 64, u64::MAX));
        assert!(!covers(u64::MAX, 1, u64::MAX, 1));
    }
}
