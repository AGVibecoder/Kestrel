//! An immutable list per reader, patched under the heap lock between passes.
//! Range identity is the Arc allocation, never the GPU virtual address.
use crate::host::{FastMap, FastSet};
use std::sync::Arc;
type Range<T> = (Arc<T>, u64, u64);
pub(crate) struct Index<T> {
    rows: Arc<Vec<Range<T>>>,
    positions: FastMap<usize, usize>,
    touched: FastSet<usize>,
}
impl<T> Default for Index<T> {
    fn default() -> Self {
        Self {
            rows: Arc::new(Vec::new()),
            positions: FastMap::default(),
            touched: FastSet::default(),
        }
    }
}
impl<T> Index<T> {
    #[inline]
    pub(crate) fn touch(&mut self, key: usize) {
        self.touched.insert(key);
    }
    pub(crate) fn pending(&self) -> usize {
        self.touched.len()
    }
    pub(crate) fn snapshot<'a>(
        &mut self,
        mut lookup: impl FnMut(usize) -> Option<(&'a Arc<T>, u64, u64)>,
    ) -> Arc<Vec<Range<T>>>
    where
        T: 'a,
    {
        // Resolve final spans, not transient remove/insert pairs. Readers
        // of a prior pass retain both their exact bounds and Arc lifetimes.
        for key in self.touched.drain() {
            match (self.positions.get(&key).copied(), lookup(key)) {
                (Some(i), Some((s, a, b))) => {
                    let old = &self.rows[i];
                    debug_assert!(Arc::ptr_eq(&old.0, s));
                    if old.1 != a || old.2 != b {
                        let row = &mut Arc::make_mut(&mut self.rows)[i];
                        row.1 = a;
                        row.2 = b;
                    }
                }
                (Some(i), None) => {
                    self.positions.remove(&key);
                    let rows = Arc::make_mut(&mut self.rows);
                    rows.swap_remove(i);
                    if let Some((s, _, _)) = rows.get(i) {
                        self.positions.insert(Arc::as_ptr(s) as usize, i);
                    }
                }
                (None, Some((s, a, b))) => {
                    self.positions.insert(key, self.rows.len());
                    Arc::make_mut(&mut self.rows).push((s.clone(), a, b));
                }
                (None, None) => {}
            }
        }
        self.rows.clone()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_reader_survives_move_and_rebind() {
        let objects: Vec<_> = (0..200).map(Arc::new).collect();
        let mut idx = Index::default();
        let mut expected = FastMap::default();
        let mut seed = 0x1452378u32;
        for pass in 0..800u64 {
            let prev = idx.rows.clone();
            let before = prev.as_ref().clone();
            for _ in 0..17 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let obj = &objects[(seed as usize >> 8) % objects.len()];
                let id = Arc::as_ptr(obj) as usize;
                if seed % 3 == 0 {
                    expected.remove(&id);
                } else {
                    expected.insert(id, (obj, pass, pass + 20));
                }
                idx.touch(id);
            }
            let after = idx.snapshot(|k| expected.get(&k).copied());
            assert_eq!(before, *prev);
            assert_eq!(after.len(), expected.len());
            assert_eq!(idx.positions.len(), expected.len());
            for (&k, &(obj, a, b)) in &expected {
                let row = &after[idx.positions[&k]];
                assert!(Arc::ptr_eq(obj, &row.0));
                assert_eq!((row.1, row.2), (a, b));
                idx.touch(k);
            }
            assert!(Arc::ptr_eq(
                &after,
                &idx.snapshot(|k| expected.get(&k).copied())
            ));
            assert_eq!(idx.pending(), 0);
        }
    }
}
