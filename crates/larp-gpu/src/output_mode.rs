//! The output mode and the sizes of the display planes composited into it
//! are independent. In particular a 1080p scene can carry a 4K UI plane.
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

type Size = (u32, u32);
static SELECTED: OnceLock<Size> = OnceLock::new();
static LAST_RESOLVED: AtomicU64 = AtomicU64::new(0);

/// Set at launch only; the title's resolution setting requires a restart.
pub fn set_present_size(width: u32, height: u32) {
    if width != 0 && height != 0 {
        let _ = SELECTED.set((width, height));
    }
}

pub(crate) fn for_planes(scene: Size, overlays: impl Iterator<Item = Size>) -> Size {
    let out = resolve(SELECTED.get().copied(), scene, overlays);
    if out.0 != 0 && out.1 != 0 {
        LAST_RESOLVED.store((u64::from(out.0) << 32) | u64::from(out.1), Ordering::Relaxed);
    }
    out
}

/// The live output resolution `(width, height)`, falling back to the selected
/// present size or the active console's default.
pub(crate) fn current_size() -> Size {
    let packed = LAST_RESOLVED.load(Ordering::Relaxed);
    if packed != 0 {
        return ((packed >> 32) as u32, packed as u32);
    }
    if let Some(&s) = SELECTED.get() {
        return s;
    }
    if crate::console::current() == crate::console::Console::SeriesS {
        (1920, 1080)
    } else {
        (3840, 2160)
    }
}

fn resolve(selected: Option<Size>, scene: Size, overlays: impl Iterator<Item = Size>) -> Size {
    selected.unwrap_or_else(|| overlays.fold(scene, |(w, h), (x, y)| (w.max(x), h.max(y))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menus_gameplay_and_hud_toggles_do_not_resize_an_explicit_output() {
        let hd = (1920, 1080);
        let uhd = (3840, 2160);
        for output in [hd, (2560, 1440), uhd] {
            for (scene, planes) in [(uhd, &[][..]), (hd, &[uhd][..]), (hd, &[][..])] {
                assert_eq!(resolve(Some(output), scene, planes.iter().copied()), output);
            }
        }
    }

    #[test]
    fn without_a_mode_the_title_still_sizes_the_display_with_all_its_planes() {
        assert_eq!(resolve(None, (1280, 720), [].into_iter()), (1280, 720));
        assert_eq!(resolve(None, (1920, 1080), [(3840, 2160)].into_iter()), (3840, 2160));
        assert_eq!(resolve(None, (1920, 1200), [(2560, 1080)].into_iter()), (2560, 1200));
    }
}
