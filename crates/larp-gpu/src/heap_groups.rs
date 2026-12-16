//! Copy-on-write groups keep the buffers picked by the heap alive for
//! each command list. Only a change of identity needs to copy a group.
//! Bounds and CPU-write checks are deliberately outside the membership cache.
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

type Page<T, O> = Vec<(usize, Arc<T>, Option<Arc<O>>)>;
type Pages<T, O> = Vec<Arc<Page<T, O>>>;
pub(crate) type Batch = Group<crate::shadow::Shadow, crate::bufobj::Object>;

pub(crate) struct Group<T, O> {
    pages: Arc<Pages<T, O>>,
    len: usize,
}

impl<T, O> Clone for Group<T, O> {
    fn clone(&self) -> Self {
        Self {
            pages: self.pages.clone(),
            len: self.len,
        }
    }
}

impl<T, O> Default for Group<T, O> {
    fn default() -> Self {
        Self {
            pages: Arc::new(vec![Arc::new(Vec::new()); 256]),
            len: 0,
        }
    }
}

impl<T, O> Group<T, O> {
    fn page(key: usize) -> usize {
        ((key >> 5) ^ (key >> 13) ^ (key >> 21)) & 255
    }
    pub(crate) fn len(&self) -> usize {
        self.len
    }
    fn find(&self, key: usize) -> Option<usize> {
        self.pages[Self::page(key)].iter().position(|v| v.0 == key)
    }
    pub(crate) fn contains(&self, key: usize) -> bool {
        self.find(key).is_some()
    }
    pub(crate) fn update(&mut self, key: usize, new: Option<(&Arc<T>, Option<&Arc<O>>)>) {
        let old = self.find(key);
        if old.is_some() == new.is_some() {
            return;
        }
        let page = Arc::make_mut(&mut Arc::make_mut(&mut self.pages)[Self::page(key)]);
        if let Some(i) = old {
            page.swap_remove(i);
            self.len -= 1;
        } else if let Some((item, object)) = new {
            debug_assert_eq!(Arc::as_ptr(item) as usize, key);
            page.push((key, item.clone(), object.cloned()));
            self.len += 1;
        }
    }
    pub(crate) fn keys(&self) -> impl Iterator<Item = usize> + '_ {
        self.pages.iter().flat_map(|p| p.iter().map(|r| r.0))
    }
    pub(crate) fn objects(&self) -> impl Iterator<Item = &Arc<O>> {
        self.pages
            .iter()
            .flat_map(|p| p.iter().filter_map(|r| r.2.as_ref()))
    }
}

pub(crate) fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        !cfg!(feature = "diagnostics")
            && crate::resident::enabled()
            && std::env::var("KESTREL_GROUP_HOLDS").as_deref() != Ok("0")
    })
}

static SHARED: AtomicU64 = AtomicU64::new(0);
static FALLBACK: AtomicU64 = AtomicU64::new(0);
pub(crate) fn note(shared: bool) {
    (if shared { &SHARED } else { &FALLBACK }).fetch_add(1, Relaxed);
}
pub(crate) fn report() {
    if enabled() {
        tracing::info!(
            shared = SHARED.load(Relaxed),
            mixed = FALLBACK.load(Relaxed),
            "Kestrel resident heap snapshots"
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn in_flight_list_keeps_old_buffers_and_observes_writes() {
        let mut book = Group::default();
        let data = Arc::new(5u64);
        let object = Arc::new(AtomicU64::new(0));
        let weak = Arc::downgrade(&data);
        let k = Arc::as_ptr(&data) as usize;
        book.update(k, Some((&data, Some(&object))));
        let old = book.clone();
        book.update(k, Some((&data, Some(&object))));
        assert!(Arc::ptr_eq(&book.pages, &old.pages));
        book.update(k, None);
        drop(data);
        object.store(1, Relaxed);
        assert!(old.contains(k) && !book.contains(k));
        assert_eq!(old.objects().next().unwrap().load(Relaxed), 1);
        assert!(weak.upgrade().is_some());
        drop(old);
        assert!(weak.upgrade().is_none());
    }
    #[test]
    fn mixed_membership_survives_collisions_and_replacements() {
        let owners: Vec<_> = (0..6500).map(Arc::new).collect();
        let mut book = Group::<_, u8>::default();
        for v in &owners {
            book.update(Arc::as_ptr(v) as usize, Some((v, None)));
        }
        let old = book.clone();
        for v in owners.iter().step_by(2) {
            book.update(Arc::as_ptr(v) as usize, None);
        }
        assert_eq!(book.keys().count(), 3250);
        assert_eq!(old.len(), 6500);
        for (i, v) in owners.iter().enumerate() {
            let k = Arc::as_ptr(v) as usize;
            assert_eq!(book.contains(k), i % 2 == 1);
            assert!(old.contains(k));
        }
    }
}
