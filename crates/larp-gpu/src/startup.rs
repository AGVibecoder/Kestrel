// Bright and dark sample positions relative to the 1080p centre and bottom.
#[rustfmt::skip]
const REGIONS: [[(i32,i32); 48]; 4] = [
[
(694, 51),(596, 44),(616, 39),(714, 47),(630, 48),(611, 36),(636, 48),(700, 44),(746, 47),(743, 42),(685, 43),(739, 36),(729, 51),(650, 48),(640, 36),(667, 49),(657, 39),(727, 51),(740, 51),(622, 46),(611, 50),(700, 42),(636, 41),(739, 42),
(605, 55),(640, 46),(619, 57),(611, 57),(694, 55),(685, 40),(608, 57),(653, 55),(709, 54),(739, 55),(736, 55),(685, 35),(658, 54),(698, 31),(596, 32),(680, 54),(637, 54),(704, 46),(722, 55),(652, 33),(735, 41),(633, 40),(690, 35),(671, 47),
],
[
(786, 42),(765, 50),(769, 35),(764, 47),(772, 32),(786, 41),(774, 43),(783, 48),(775, 43),(770, 35),(782, 45),(778, 34),(782, 52),(770, 32),(773, 55),(766, 50),(783, 46),(773, 43),(769, 52),(780, 51),(779, 54),(781, 52),(775, 32),(764, 43),
(787, 52),(761, 57),(786, 32),(764, 54),(762, 54),(789, 53),(784, 32),(781, 57),(764, 32),(764, 55),(789, 50),(789, 40),(761, 54),(766, 57),(787, 53),(787, 34),(762, 32),(786, 33),(788, 51),(789, 56),(789, 33),(779, 43),(781, 38),(774, 51),
],
[
(810, 42),(810, 38),(839, 41),(823, 48),(862, 51),(852, 48),(811, 51),(870, 49),(870, 42),(860, 43),(834, 37),(870, 44),(839, 39),(871, 42),(876, 45),(838, 38),(877, 37),(823, 41),(871, 45),(874, 51),(848, 45),(814, 43),(870, 51),(823, 42),
(817, 54),(832, 53),(832, 46),(876, 54),(844, 46),(808, 32),(854, 33),(825, 31),(822, 32),(848, 53),(810, 57),(813, 55),(808, 56),(814, 31),(849, 32),(838, 31),(807, 48),(867, 45),(853, 33),(828, 54),(873, 56),(843, 37),(867, 33),(841, 46),
],
[
(912, 54),(910, 54),(907, 50),(896, 42),(910, 43),(902, 52),(914, 47),(901, 53),(905, 39),(905, 33),(916, 48),(913, 44),(913, 34),(916, 47),(912, 33),(901, 52),(903, 32),(899, 45),(912, 46),(906, 52),(897, 51),(906, 37),(898, 46),(908, 53),
(892, 49),(908, 41),(898, 57),(917, 32),(903, 41),(894, 34),(892, 57),(894, 52),(919, 53),(893, 53),(907, 43),(894, 53),(893, 33),(918, 57),(918, 34),(914, 57),(895, 53),(892, 50),(901, 38),(895, 33),(896, 54),(897, 56),(917, 53),(894, 56),
],
];
// Second prompt layout observed in a 4:3 viewport centered within the output.
#[rustfmt::skip]
const INSET: [[(i32, i32); 48]; 4] = [
[(440, 44),(546, 52),(510, 50),(452, 38),(528, 36),(440, 50),(450, 50),(526, 48),(554, 50),(462, 40),(440, 48),(468, 48),(554, 44),(472, 42),(536, 46),(466, 50),(554, 38),(478, 42),(510, 46),(440, 38),(510, 38),(530, 46),(524, 46),(438, 44),(540, 32),(436, 32),(548, 56),(518, 36),(546, 54),(454, 48),(536, 32),(516, 56),(438, 52),(538, 34),(508, 52),(484, 34),(488, 52),(552, 42),(462, 42),(446, 52),(556, 32),(490, 32),(454, 34),(514, 32),(552, 32),(440, 32),(532, 34),(506, 34)],
[(584, 32),(576, 48),(572, 38),(588, 48),(576, 52),(578, 54),(588, 52),(574, 50),(576, 36),(578, 36),(574, 52),(576, 44),(590, 44),(580, 36),(580, 32),(590, 42),(586, 36),(582, 34),(572, 44),(572, 50),(584, 48),(578, 56),(584, 54),(590, 48),(570, 54),(576, 40),(578, 46),(588, 54),(590, 32),(594, 38),(568, 54),(594, 32),(592, 46),(594, 52),(584, 42),(592, 40),(592, 44),(568, 48),(594, 40),(570, 50),(568, 50),(568, 42),(574, 38),(576, 42),(586, 40),(592, 48),(570, 52),(594, 36)],
[(608, 46),(638, 40),(644, 46),(652, 36),(644, 40),(608, 38),(610, 50),(656, 40),(612, 46),(658, 48),(658, 46),(608, 44),(628, 44),(630, 40),(614, 48),(638, 42),(608, 48),(624, 38),(608, 42),(652, 38),(652, 44),(610, 42),(654, 52),(626, 48),(644, 56),(646, 42),(622, 50),(620, 40),(614, 44),(656, 54),(606, 40),(604, 56),(620, 46),(640, 44),(662, 40),(662, 32),(634, 38),(646, 38),(602, 54),(606, 52),(646, 54),(602, 32),(620, 38),(602, 42),(650, 42),(628, 56),(626, 34),(604, 36)],
[(686, 36),(678, 52),(686, 38),(684, 52),(676, 44),(672, 44),(686, 44),(682, 34),(678, 56),(672, 42),(686, 42),(680, 38),(676, 34),(676, 36),(674, 42),(678, 54),(684, 34),(680, 56),(670, 44),(684, 42),(674, 40),(686, 34),(678, 50),(678, 48),(666, 52),(670, 50),(678, 46),(682, 48),(672, 56),(674, 50),(676, 38),(678, 44),(666, 48),(666, 54),(686, 32),(666, 34),(682, 38),(668, 44),(676, 46),(666, 50),(666, 46),(684, 50),(680, 44),(672, 32),(688, 52),(676, 40),(668, 42),(666, 44)]
];
// One-shot Player confirmation, scoped to a live Kestrel loading window.
use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};
use windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{GetForegroundWindow, GetPropW},
};

static DONE: AtomicBool = AtomicBool::new(false);
static ARMED: AtomicBool = AtomicBool::new(false);
static WORLD: AtomicBool = AtomicBool::new(false);
static TICK: AtomicBool = AtomicBool::new(false);
static GATE: Mutex<Gate> = Mutex::new(Gate {
    last: None,
    attempts: 0,
    matched: false,
    down: None,
    game: 0,
});

struct Gate {
    last: Option<Instant>,
    attempts: u8,
    matched: bool,
    down: Option<Instant>,
    game: usize,
}

fn allowed(game: usize) -> bool {
    static WINDOW: OnceLock<usize> = OnceLock::new();
    let window = *WINDOW.get_or_init(|| {
        std::env::var("KESTREL_STARTUP_HWND")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or_default()
    });
    // SAFETY: window queries only. A stale HWND or a skipped overlay has no matching property.
    window != 0
        && game != 0
        && unsafe {
            GetForegroundWindow().0 as usize == game
                && GetPropW(HWND(window as _), windows::core::w!("Kestrel.AutoPlayer")).0 as usize
                    == std::process::id() as usize
        }
}

pub(crate) fn sample(hwnd: HWND) -> bool {
    if DONE.load(Ordering::Relaxed)
        || crate::pipeline::holding_input()
        || ARMED.load(Ordering::Acquire)
    {
        return false;
    }
    let mut g = GATE.lock().unwrap();
    if g.last
        .is_some_and(|t| t.elapsed() < Duration::from_millis(450))
    {
        return false;
    }
    g.last = Some(Instant::now());
    g.game = hwnd.0 as usize;
    if std::env::var_os("KESTREL_STARTUP_HWND").is_none() {
        DONE.store(true, Ordering::Release);
        return false;
    }
    let foreground = allowed(g.game);
    eligible(&mut g, foreground)
}

fn eligible(g: &mut Gate, foreground: bool) -> bool {
    if !foreground {
        g.matched = false;
        return false;
    }
    // Only spend attempts on eligible foreground frames. Alt+Tab may last minutes.
    g.attempts += 1;
    if g.attempts > 40 {
        tracing::info!("kestrel startup: manual Player confirmation");
        DONE.store(true, Ordering::Release);
        return false;
    }
    true
}

pub(crate) fn inspect(w: usize, h: usize, pitch: usize, rows: &[u8]) {
    let hit = player(w, h, pitch, rows);
    let mut g = GATE.lock().unwrap();
    if hit && g.matched && allowed(g.game) && !DONE.load(Ordering::Acquire) {
        ARMED.store(true, Ordering::Release);
    }
    g.matched = hit;
}

/// Only the title's own input reading can receive the short confirm pulse.
pub fn confirm(busy: bool) -> bool {
    if !ARMED.load(Ordering::Acquire) {
        return false;
    }
    let mut g = GATE.lock().unwrap();
    if !DONE.load(Ordering::Acquire)
        && !busy
        // busy includes the interactive settings menu. A passive FPS panel is fine.
        && allowed(g.game)
        && g.last
            .is_some_and(|t| t.elapsed() < Duration::from_millis(800))
    {
        let start = g.down.get_or_insert_with(|| {
            tracing::info!("kestrel startup: confirming Player");
            Instant::now()
        });
        if start.elapsed() < Duration::from_millis(95) {
            return true;
        }
    }
    // Lost focus or busy before the pulse? Require two fresh prompt frames.
    if g.down.is_some() {
        DONE.store(true, Ordering::Release);
    }
    g.matched = false;
    ARMED.store(false, Ordering::Release);
    false
}

pub fn phases_complete() {
    DONE.store(true, Ordering::Release);
    WORLD.store(true, Ordering::Release);
}

pub fn game_tick() {
    if !TICK.load(Ordering::Relaxed) && WORLD.load(Ordering::Acquire) {
        TICK.store(true, Ordering::Release);
    }
}

// A title tick can precede world rendering by many seconds. Sample only
// successful presents after the phase barrier, and never count the cumulative
// draw total as the first frame. Allow interspersed generated frames.
#[derive(Default)]
struct WorldFrames {
    previous: Option<u64>,
    recent: u8,
}

impl WorldFrames {
    fn observe(&mut self, total: u64) -> bool {
        let Some(last) = self.previous.replace(total) else { return false };
        let scene = total.saturating_sub(last) >= 512;
        self.recent = (self.recent << 1) | u8::from(scene);
        self.recent.count_ones() >= 2
    }
}

pub(crate) fn presented() {
    static READY: std::sync::Once = std::sync::Once::new();
    if READY.is_completed() || !TICK.load(Ordering::Acquire) {
        return;
    }
    static SAMPLES: OnceLock<Mutex<WorldFrames>> = OnceLock::new();
    let mut frames = SAMPLES.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if frames.observe(crate::draw::drawn()) {
        READY.call_once(|| {
            tracing::info!("kestrel startup: gameplay presented");
            crate::heap_history::presented();
            crate::gpu8::arm();
            crate::gpu10::presented();
        });
    }
}

fn player(w: usize, h: usize, pitch: usize, rows: &[u8]) -> bool {
    if h < 540 || w < 960 || pitch < w * 4 || rows.len() < pitch * (h - 1) + w * 4 {
        return false;
    }
    let scale = (h as f64 / 1080.).min(w as f64 / 1920.);
    for dy in -4..=4 {
        for dx in -6..=6 {
            if [&REGIONS, &INSET].iter().any(|layout| layout.iter().all(|region| {
                region.chunks(24).enumerate().all(|(tone, points)| {
                    points
                        .iter()
                        .filter(|&&(x, y)| {
                            let col = w as i32 / 2 + (x as f64 * scale).round() as i32 + dx;
                            let row = h as i32 - (y as f64 * scale).round() as i32 + dy;
                            let i = row as usize * pitch + col as usize * 4;
                            let p = &rows[i..i + 3];
                            if tone == 0 {
                                p.iter().all(|&v| v > 150)
                            } else {
                                p.iter().all(|&v| v < 100)
                            }
                        })
                        .count()
                        >= 20
                })
            })) {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loading_ticks_and_single_spikes_do_not_reveal_the_game() {
        let mut frames = WorldFrames::default();
        let mut total = 100_000;
        for delta in [0, 10, 11, 12, 16, 2000, 10, 10, 10, 10, 10, 10, 10, 10, 5814, 0, 0, 0] {
            total += delta;
            assert!(!frames.observe(total));
        }
        assert!(frames.observe(total + 5820));
    }

    #[test]
    fn background_time_never_spends_player_attempts() {
        let mut g = Gate { last: None, attempts: 0, matched: true, down: None, game: 1 };
        for _ in 0..500 {
            assert!(!eligible(&mut g, false));
        }
        assert!(!g.matched);
        assert!(eligible(&mut g, true));
        assert_eq!(g.attempts, 1);
    }

    #[test]
    fn only_a_complete_prompt_matches() {
        for (w, h) in [(1920, 1080), (3440, 1440), (2560, 1440)] {
            let pitch = w * 4 + 128;
            let mut rows = vec![0u8; pitch * h];
            assert!(!player(w, h, pitch, &rows));
            for (part, region) in REGIONS.iter().enumerate() {
                for &(x, y) in &region[..24] {
                    let col = w / 2 + (x as f64 * h as f64 / 1080.).round() as usize;
                    let row = h - (y as f64 * h as f64 / 1080.).round() as usize;
                    let i = row * pitch + col * 4;
                    rows[i..i + 3].fill(255);
                }
                assert_eq!(player(w, h, pitch, &rows), part == 3);
            }
            rows.fill(255);
            assert!(!player(w, h, pitch, &rows));
        }
    }
}
