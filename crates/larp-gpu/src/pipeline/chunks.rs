//! `LARP_CHUNKS=1` (beta, off by default): pipelines made ahead of their first
//! draw by where the player stands, as a block game loads the chunks around
//! its player.
//!
//! Atlas Package v2.2 (GPL-3.0-or-later): the Atlas chunk loader
//! (`larp/chunks.rs`, `atlas.patch`, `budget-fix.patch`) and its automatic
//! learning (Atlas L11), ported to Kestrel's own pipeline maker
//! ([`super::make`]): Kestrel releases a graphics pipeline made at the menu
//! as soon as it is made (its blob on disk), and a first draw makes it again
//! from that blob on the thread that asks. The chunk loader hands the
//! pipelines of the place around the player to the workers ahead of that
//! draw, and those are kept when made.
//!
//! Each first ask in play is written down with the cell the player stood in
//! (25 m x 25 m, 8 m high: rooms above and below are cells of their own), in
//! `chunk-pipelines.txt` beside the pipeline blobs, a list that grows with
//! play. While the player moves, the pipelines of the cells around are made
//! by the workers before a draw asks, and kept:
//!
//! - near ring (made at once, two workers at most): 50 m on foot, 100 m in
//!   a vehicle;
//! - far ring (lazily, one worker, only while nothing else is asked for):
//!   to 100 m on foot, 150 m in a vehicle.
//!
//! `LARP_CHUNKS_ATLAS=1` adds the Atlas's cells (`atlas-cells.txt`,
//! `atlas-effects.txt`, worked out offline from the game's files) as a second
//! source; `=only` uses them alone (the learned library is not read, learned
//! nor written).
//!
//! The player's position comes from the app ([`install`]: in Kestrel the
//! camera of the title's viewport records, which stands a few metres from
//! the player), read on a thread of this module four times a second and
//! published to `crate::place`.
//!
//! General pipelines (`chunk-general.txt`, grows with play) are the ones not
//! tied to a place: asked for in a run's first [`ENTRY_SECS`] in the world,
//! seen in places [`SPREAD_M`] or more apart, used in half the frames since
//! their first ask, or asked for late after a release; and (Atlas L11) every
//! key a run asked for that was not ready ([`autolearn`]). They are made at
//! the menu, wherever the run starts, and never released.
//!
//! Every place a pipeline is used is learned, not only its first: one used
//! again after [`AGAIN_FRAMES`] idle frames is written down in the cell the
//! player stands in then (`make::ready` → [`note_again`]).
//!
//! Released (`LARP_CHUNKS_RELEASE`, on with the chunks; `=0` keeps all): a
//! graphics pipeline that is not general, idle [`IDLE_FRAMES`] or more, and
//! whose cells are all [`RELEASE_FOOT_M`] (on foot) or [`RELEASE_CAR_M`] (in
//! a vehicle) or more away gives its host pipeline back
//! (`make::release_idle`); it is made ahead again from its blob when the
//! player comes back. Never released: compute pipelines, ones neither the
//! library nor the Atlas has. [`budget`] (`LARP_CHUNKS_MAX`) caps how many
//! are held made ahead at once.
//!
//! Research lists beside the library (tab-separated, one run each):
//!
//! - `chunk-asks.tsv`: each first ask in play, where the player stood, what
//!   it was (ready, late, not ahead, made otherwise; back after a release),
//!   how far the nearest cell the library knew it in was, and how far and
//!   how long before the ask it was handed to the workers;
//! - `chunk-slow.tsv`: makings of 100 ms or more for a first use;
//! - `chunk-timeline.tsv` (`LARP_CHUNKS_ACTIVE=1`): every 10 s, the position,
//!   pipelines held, used, used in nearly every frame, released, the
//!   process's memory;
//! - `chunk-usage.tsv` (`LARP_CHUNKS_ACTIVE=1`): every asked pipeline, its
//!   shaders and in how many frames it was used.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::make::Ahead;
use crate::place::{CELL_XY, CELL_Z, Cell};

const FILE: &str = "chunk-pipelines.txt";

/// Whether the chunks are on (`LARP_CHUNKS=1`).
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_CHUNKS").is_ok_and(|v| v.trim() == "1"))
}

/// `LARP_CHUNKS_ATLAS=1` (with the chunks): a second source beside the
/// library, worked out offline from the game's files (`tools/atlas_cells.py`
/// of the Atlas package): for every 25 m cell the material effects of the
/// map objects placed there, and for every effect the exact pipeline keys of
/// its passes (by shader container hash). The cells around the player hand
/// those keys to the workers in the same rings as the library's, so a place
/// never visited is made ahead too. Plain drawables (no bones, not a fragment)
/// bring only their effects' non-skinned passes. `=only`: library-less, the
/// learned library is not read, learned nor written; the general set stays
/// (not tied to a place). `=1`: both. Off: the loader as before.
fn atlas_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| on() && std::env::var("LARP_CHUNKS_ATLAS").is_ok_and(|v| matches!(v.trim(), "1" | "only")))
}

/// `LARP_CHUNKS_ATLAS=only` ([`atlas_on`]).
fn atlas_only() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| atlas_on() && std::env::var("LARP_CHUNKS_ATLAS").is_ok_and(|v| v.trim() == "only"))
}

const ATLAS_CELLS_FILE: &str = "atlas-cells.txt";
const ATLAS_EFFECTS_FILE: &str = "atlas-effects.txt";

/// The Atlas tables ([`atlas_on`]), read once.
struct Atlas {
    /// Per (x, y) cell: effects of fragments / boned drawables (both
    /// variants), effects only on plain drawables (non-skinned only).
    cells: HashMap<(i32, i32), (Vec<u16>, Vec<u16>)>,
    /// Per effect: indices into `keys` of its non-skinned and skinned passes.
    plain: Vec<Vec<u32>>,
    skinned: Vec<Vec<u32>>,
    keys: Vec<String>,
    index: HashMap<String, u32>,
}

static ATLAS: OnceLock<Option<Atlas>> = OnceLock::new();

fn atlas() -> Option<&'static Atlas> {
    if !atlas_on() {
        return None;
    }
    ATLAS
        .get_or_init(|| {
            let dir = super::blobs::dir()?;
            let read = |file: &str| match std::fs::read_to_string(dir.join(file)) {
                Ok(text) => Some(text),
                Err(e) => {
                    tracing::warn!(file, error = %e, "pipeline chunks: no Atlas table, the Atlas stays off");
                    None
                }
            };
            let effects = read(ATLAS_EFFECTS_FILE)?;
            let cells = read(ATLAS_CELLS_FILE)?;
            let a = Atlas::parse(&effects, &cells);
            tracing::info!(
                cells = a.cells.len(),
                effects = a.plain.len(),
                keys = a.keys.len(),
                "pipeline chunks: atlas read (LARP_CHUNKS_ATLAS)"
            );
            Some(a)
        })
        .as_ref()
}

impl Atlas {
    /// From the effects' table (`e <id> <p|s> <key>` lines) and the cells'
    /// (`c <x> <y> <all ids|-> <plain ids|->` lines).
    fn parse(effects: &str, cells: &str) -> Atlas {
        let mut a = Atlas { cells: HashMap::new(), plain: Vec::new(), skinned: Vec::new(), keys: Vec::new(), index: HashMap::new() };
        for line in effects.lines() {
            let mut it = line.split_ascii_whitespace();
            let (Some("e"), Some(id), Some(var), Some(key)) = (it.next(), it.next(), it.next(), it.next()) else {
                continue;
            };
            let Ok(id) = id.parse::<usize>() else { continue };
            let k = match a.index.get(key) {
                Some(&k) => k,
                None => {
                    let k = a.keys.len() as u32;
                    a.keys.push(key.to_owned());
                    a.index.insert(key.to_owned(), k);
                    k
                }
            };
            if a.plain.len() <= id {
                a.plain.resize_with(id + 1, Vec::new);
                a.skinned.resize_with(id + 1, Vec::new);
            }
            if var == "s" { a.skinned[id].push(k) } else { a.plain[id].push(k) }
        }
        let ids = |s: &str| -> Vec<u16> {
            if s == "-" { Vec::new() } else { s.split(',').filter_map(|v| v.parse().ok()).collect() }
        };
        for line in cells.lines() {
            let mut it = line.split_ascii_whitespace();
            let (Some("c"), Some(x), Some(y), Some(all), Some(plain)) =
                (it.next(), it.next(), it.next(), it.next(), it.next())
            else {
                continue;
            };
            let (Ok(x), Ok(y)) = (x.parse(), y.parse()) else { continue };
            a.cells.insert((x, y), (ids(all), ids(plain)));
        }
        a
    }

    /// The key indices of cell `c`'s objects.
    fn cell_keys(&self, c: (i32, i32), out: &mut Vec<u32>) {
        let Some((all, plain)) = self.cells.get(&c) else { return };
        for &e in all {
            let e = usize::from(e);
            out.extend(self.plain.get(e).into_iter().flatten());
            out.extend(self.skinned.get(e).into_iter().flatten());
        }
        for &e in plain {
            out.extend(self.plain.get(usize::from(e)).into_iter().flatten());
        }
    }

    /// The key indices of the cells within `r` m of `p`.
    fn within(&self, p: [f32; 3], r: f32) -> HashSet<u32> {
        let c = cell_of(p);
        let reach = (r / CELL_XY).ceil() as i32 + 1;
        let mut effects_all: HashSet<u16> = HashSet::new();
        let mut effects_plain: HashSet<u16> = HashSet::new();
        for dx in -reach..=reach {
            for dy in -reach..=reach {
                if horizontal((c.0 + dx, c.1 + dy, 0), p) > r + CELL_XY * 0.71 {
                    continue;
                }
                if let Some((all, plain)) = self.cells.get(&(c.0 + dx, c.1 + dy)) {
                    effects_all.extend(all);
                    effects_plain.extend(plain);
                }
            }
        }
        let mut out = HashSet::new();
        for &e in &effects_all {
            out.extend(self.plain.get(usize::from(e)).into_iter().flatten());
            out.extend(self.skinned.get(usize::from(e)).into_iter().flatten());
        }
        for &e in effects_plain.difference(&effects_all) {
            out.extend(self.plain.get(usize::from(e)).into_iter().flatten());
        }
        out
    }
}

/// Whether a shader cache build that leaves out what play never asked for
/// (`LARP_PIPELINE_USED_ONLY`, `make::unused_left_out`) builds the pipeline
/// with `key` all the same: with the chunks on, the general set and (with
/// `LARP_CHUNKS_ATLAS`) every Atlas key, as the package's
/// `larp precompile --if-needed` does before play.
pub(super) fn preload_wants(key: &str) -> bool {
    on() && (with_general(|g| g.keys.contains(key)) || atlas().is_some_and(|a| a.index.contains_key(key)))
}

/// Most pipelines made ahead in a run (`LARP_CHUNKS_MAX`, default 8000).
fn budget() -> usize {
    static N: OnceLock<usize> = OnceLock::new();
    *N.get_or_init(|| std::env::var("LARP_CHUNKS_MAX").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(8000))
}

/// `LARP_CHUNKS_ACTIVE=1`: the timeline and usage lists (with or without
/// the chunks themselves).
pub(crate) fn active_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_CHUNKS_ACTIVE").is_ok_and(|v| v.trim() == "1"))
}

/// Release out of range ([`release`]): on with the chunks unless `LARP_CHUNKS_RELEASE=0`.
fn release_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| on() && !std::env::var("LARP_CHUNKS_RELEASE").is_ok_and(|v| v.trim() == "0"))
}

/// Frames a pipeline must have gone unused before its release.
const IDLE_FRAMES: u64 = 600;
/// Released only when every cell it was seen in is this far, m.
const RELEASE_FOOT_M: f32 = 300.0;
const RELEASE_CAR_M: f32 = 400.0;
/// Asked for within this many seconds of entering the world: general.
const ENTRY_SECS: f64 = 30.0;
/// Seen in cells this far apart: general.
const SPREAD_M: f32 = 100.0;
/// Used again after this many idle frames: its place is written down again.
pub(super) const AGAIN_FRAMES: u64 = 300;
const GENERAL_FILE: &str = "chunk-general.txt";

/// General pipelines (see the module's notes), with the ones not on disk yet.
struct General {
    keys: HashSet<String>,
    fresh: Vec<(String, &'static str)>,
}
static GENERAL: Mutex<Option<General>> = Mutex::new(None);
/// General keys added this run, by why: entry, spread, share, late after release.
static GENERAL_NEW: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
/// When the player's position was first known in this run (world entry).
static ENTERED: OnceLock<Instant> = OnceLock::new();

/// Keys used again after being idle, for [`learn_again`].
static AGAIN: Mutex<Vec<String>> = Mutex::new(Vec::new());
static NOTED_AGAIN: AtomicU64 = AtomicU64::new(0);

/// The keys of a general list's text (`key [why]` per line).
fn general_keys(text: &str) -> HashSet<String> {
    text.lines().filter_map(|line| line.split_ascii_whitespace().next()).map(str::to_owned).collect()
}

fn with_general<R>(f: impl FnOnce(&mut General) -> R) -> R {
    let mut g = GENERAL.lock().unwrap_or_else(|e| e.into_inner());
    let g = g.get_or_insert_with(|| {
        let keys = super::blobs::dir()
            .and_then(|dir| std::fs::read_to_string(dir.join(GENERAL_FILE)).ok())
            .map(|text| general_keys(&text))
            .unwrap_or_default();
        tracing::info!(keys = keys.len(), "pipeline chunks: general pipelines read");
        General { keys, fresh: Vec::new() }
    });
    f(g)
}

/// Adds `key` to the general pipelines; `why` 0 entry, 1 spread, 2 share, 3 late after release.
fn general_add(key: &str, why: usize) {
    const WHY: [&str; 4] = ["entry", "spread", "share", "late_after_release"];
    let added = with_general(|g| {
        let added = g.keys.insert(key.to_owned());
        if added {
            g.fresh.push((key.to_owned(), WHY[why]));
        }
        added
    });
    if added {
        GENERAL_NEW[why].fetch_add(1, Relaxed);
    }
}

/// Whether cells lie [`SPREAD_M`] or more apart (their bounding box's diagonal).
fn spread(cells: &[Cell]) -> bool {
    let (mut x0, mut x1, mut y0, mut y1) = (i32::MAX, i32::MIN, i32::MAX, i32::MIN);
    for c in cells {
        x0 = x0.min(c.0);
        x1 = x1.max(c.0);
        y0 = y0.min(c.1);
        y1 = y1.max(c.1);
    }
    let dx = (x1 - x0) as f32 * CELL_XY;
    let dy = (y1 - y0) as f32 * CELL_XY;
    cells.len() > 1 && (dx * dx + dy * dy).sqrt() >= SPREAD_M
}

/// A pipeline was used again after [`AGAIN_FRAMES`] idle frames (`make::ready`).
pub(crate) fn note_again(key: &str) {
    if !on() || !STARTED.load(Relaxed) {
        return;
    }
    AGAIN.lock().unwrap_or_else(|e| e.into_inner()).push(key.to_owned());
}

/// Writes down the place of the pipelines used again (on the chunks' thread).
fn learn_again(p: [f32; 3]) {
    let keys = std::mem::take(&mut *AGAIN.lock().unwrap_or_else(|e| e.into_inner()));
    if keys.is_empty() {
        return;
    }
    let cell = cell_of(p);
    let spread_now: Vec<String> = with_library(|lib| {
        let mut spread_now = Vec::new();
        for key in keys {
            if lib.cells.entry(cell).or_default().insert(key.clone()) {
                lib.keys += 1;
                lib.fresh.push((cell, key.clone()));
                let cells = lib.key_cells.entry(key.clone()).or_default();
                cells.push(cell);
                NOTED_AGAIN.fetch_add(1, Relaxed);
                if spread(cells) {
                    spread_now.push(key);
                }
            }
        }
        spread_now
    })
    .unwrap_or_default();
    for key in spread_now {
        general_add(&key, 1);
    }
}

/// Hands the general pipelines to the workers (at the menu).
fn ahead_general() {
    let keys: Vec<String> = with_general(|g| g.keys.iter().cloned().collect());
    let (mut queued, mut made, mut unknown, mut full) = (0u32, 0u32, 0u32, false);
    {
        let mut ahead = AHEAD.lock().unwrap_or_else(|e| e.into_inner());
        let ahead = ahead.get_or_insert_with(HashMap::new);
        let at = Instant::now();
        for key in keys {
            if ahead.contains_key(&key) {
                continue;
            }
            if ahead.len() >= budget() {
                full = true;
                break;
            }
            match super::make::ahead(&key, true) {
                Ahead::Queued => {
                    ahead.insert(key, ([0.0; 3], at));
                    QUEUED_AHEAD.fetch_add(1, Relaxed);
                    queued += 1;
                }
                Ahead::Made => made += 1,
                Ahead::Unknown => unknown += 1,
            }
        }
    }
    tracing::info!(
        queued,
        made_already = made,
        not_listed = unknown,
        budget_full = full,
        "pipeline chunks: general pipelines queued at the menu"
    );
}

/// When the chunks' thread started (the lists' seconds).
static T0: OnceLock<Instant> = OnceLock::new();

fn secs() -> f64 {
    T0.get().map_or(0.0, |t| t.elapsed().as_secs_f64())
}

struct Library {
    cells: HashMap<Cell, HashSet<String>>,
    /// The cells each key is in.
    key_cells: HashMap<String, Vec<Cell>>,
    /// Pairs not on disk yet.
    fresh: Vec<(Cell, String)>,
    keys: usize,
}

static LIBRARY: Mutex<Option<Library>> = Mutex::new(None);
/// Keys handed to the workers ahead of a draw (and held made), with where
/// the player stood and when.
static AHEAD: Mutex<Option<HashMap<String, ([f32; 3], Instant)>>> = Mutex::new(None);

/// Rows for the research lists, written by the chunks' thread ([`flush`]).
static ASKS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static SLOW: Mutex<Vec<String>> = Mutex::new(Vec::new());

static RELEASED: AtomicU64 = AtomicU64::new(0);
static BACK_READY: AtomicU64 = AtomicU64::new(0);
static BACK_LATE: AtomicU64 = AtomicU64::new(0);

static QUEUED_AHEAD: AtomicU64 = AtomicU64::new(0);
static MADE_AHEAD: AtomicU64 = AtomicU64::new(0);
/// Handed over, never asked for, and dropped out of range ([`release`]).
static DROPPED_AHEAD: AtomicU64 = AtomicU64::new(0);
/// Keys of the library or the Atlas no pipeline of this run has (never
/// listed nor created): nothing to make ahead.
static UNKNOWN_KEYS: AtomicU64 = AtomicU64::new(0);
static HITS: AtomicU64 = AtomicU64::new(0);
static LATE: AtomicU64 = AtomicU64::new(0);
static MISSES: AtomicU64 = AtomicU64::new(0);
/// First uses made before they were asked for, not ahead by place (compute
/// pipelines the menu keeps): not written down, nothing to make ahead.
static MADE_OTHERWISE: AtomicU64 = AtomicU64::new(0);
static NOTED: AtomicU64 = AtomicU64::new(0);
static NO_POSITION: AtomicU64 = AtomicU64::new(0);
static STARTED: AtomicBool = AtomicBool::new(false);

fn with_library<R>(f: impl FnOnce(&mut Library) -> R) -> Option<R> {
    // Library-less (`LARP_CHUNKS_ATLAS=only`): the learned library is not
    // read, learned, nor written (the general set still is).
    if atlas_only() {
        return None;
    }
    let mut lib = LIBRARY.lock().unwrap_or_else(|e| e.into_inner());
    if lib.is_none() {
        let dir = super::blobs::dir()?;
        let mut cells: HashMap<Cell, HashSet<String>> = HashMap::new();
        let mut key_cells: HashMap<String, Vec<Cell>> = HashMap::new();
        let mut keys = 0;
        if let Ok(text) = std::fs::read_to_string(dir.join(FILE)) {
            for line in text.lines() {
                let mut it = line.split_ascii_whitespace();
                let (Some(x), Some(y), Some(z), Some(key)) = (it.next(), it.next(), it.next(), it.next()) else {
                    continue;
                };
                let (Ok(x), Ok(y), Ok(z)) = (x.parse(), y.parse(), z.parse()) else { continue };
                if cells.entry((x, y, z)).or_default().insert(key.to_owned()) {
                    keys += 1;
                    key_cells.entry(key.to_owned()).or_default().push((x, y, z));
                }
            }
        }
        tracing::info!(cells = cells.len(), pairs = keys, "pipeline chunks: library read");
        *lib = Some(Library { cells, key_cells, fresh: Vec::new(), keys });
    }
    lib.as_mut().map(f)
}

/// A draw or dispatch asked for the pipeline with `key` for the first time
/// in this run; `made` whether it was made already.
pub(crate) fn note(key: &str, made: bool) {
    if !on() || !STARTED.load(Relaxed) {
        return;
    }
    let ahead = AHEAD.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|a| a.get(key).copied());
    let kind = match (ahead.is_some(), made) {
        (true, true) => {
            HITS.fetch_add(1, Relaxed);
            "ready"
        }
        (true, false) => {
            LATE.fetch_add(1, Relaxed);
            "late"
        }
        (false, true) => {
            MADE_OTHERWISE.fetch_add(1, Relaxed);
            "made_otherwise"
        }
        (false, false) => {
            MISSES.fetch_add(1, Relaxed);
            "not_ahead"
        }
    };
    let Some((p, car)) = crate::place::player() else {
        NO_POSITION.fetch_add(1, Relaxed);
        return;
    };
    let cell = cell_of(p);
    let record = kind != "made_otherwise";
    let (nearest, spread_now) = with_library(|lib| {
        let nearest = nearest_known(lib, key, p);
        let mut spread_now = false;
        if record && lib.cells.entry(cell).or_default().insert(key.to_owned()) {
            lib.keys += 1;
            lib.fresh.push((cell, key.to_owned()));
            let cells = lib.key_cells.entry(key.to_owned()).or_default();
            cells.push(cell);
            spread_now = spread(cells);
            NOTED.fetch_add(1, Relaxed);
        }
        (nearest, spread_now)
    })
    .unwrap_or((None, false));
    if record && ENTERED.get().is_some_and(|t| t.elapsed().as_secs_f64() < ENTRY_SECS) {
        general_add(key, 0);
    } else if spread_now {
        general_add(key, 1);
    }
    ask_row(kind, p, car, nearest, ahead, key);
}

/// The next ask for a pipeline released out of range ([`release`]):
/// `made` whether it was made ahead again by then.
pub(crate) fn note_back(key: &str, made: bool) {
    if !on() {
        return;
    }
    let kind = if made {
        BACK_READY.fetch_add(1, Relaxed);
        "back_ready"
    } else {
        BACK_LATE.fetch_add(1, Relaxed);
        // Released and wanted again before it was made: never again.
        general_add(key, 3);
        "back_late"
    };
    let ahead = AHEAD.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|a| a.get(key).copied());
    let Some((p, car)) = crate::place::player() else { return };
    let nearest = with_library(|lib| nearest_known(lib, key, p)).flatten();
    ask_row(kind, p, car, nearest, ahead, key);
}

/// How far the nearest cell the library has `key` in is from `p`
/// (horizontally, to the cell's middle), m.
fn nearest_known(lib: &Library, key: &str, p: [f32; 3]) -> Option<f32> {
    lib.key_cells.get(key)?.iter().map(|c| horizontal(*c, p)).min_by(f32::total_cmp)
}

fn horizontal(c: Cell, p: [f32; 3]) -> f32 {
    crate::place::to_cell((c.0, c.1), [p[0], p[1]])
}

fn ask_row(kind: &str, p: [f32; 3], car: bool, nearest: Option<f32>, ahead: Option<([f32; 3], Instant)>, key: &str) {
    let (lead_m, lead_s) = ahead.map_or((String::new(), String::new()), |(q, at)| {
        let d = ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt();
        (format!("{d:.1}"), format!("{:.2}", at.elapsed().as_secs_f64()))
    });
    let row = format!(
        "{:.2}\t{:.1}\t{:.1}\t{:.1}\t{}\t{kind}\t{}\t{lead_m}\t{lead_s}\t{key}\n",
        secs(),
        p[0],
        p[1],
        p[2],
        u8::from(car),
        nearest.map_or(String::new(), |d| format!("{d:.1}")),
    );
    ASKS.lock().unwrap_or_else(|e| e.into_inner()).push(row);
}

/// A first use's making took 100 ms or more (`make::timed_make`): `how` 1
/// from its blob, 2 compiled; `here` on the asking title thread.
pub(super) fn slow(ms: f64, how: u8, here: bool, key: &str, name: &str) {
    if !on() && !active_on() {
        return;
    }
    let pos = crate::place::player();
    let (x, y, z) = pos.map_or((String::new(), String::new(), String::new()), |(p, _)| {
        (format!("{:.1}", p[0]), format!("{:.1}", p[1]), format!("{:.1}", p[2]))
    });
    let how = match how {
        1 => "blob",
        2 => "compiled",
        _ => "neither",
    };
    let row = format!("{:.2}\t{ms:.1}\t{how}\t{}\t{x}\t{y}\t{z}\t{key}\t{name}\n", secs(), u8::from(here));
    SLOW.lock().unwrap_or_else(|e| e.into_inner()).push(row);
}

const ASKS_FILE: &str = "chunk-asks.tsv";
const SLOW_FILE: &str = "chunk-slow.tsv";
const TIMELINE_FILE: &str = "chunk-timeline.tsv";
const USAGE_FILE: &str = "chunk-usage.tsv";

/// Starts this run's lists with their headers.
fn begin_lists() {
    let Some(dir) = super::blobs::dir() else { return };
    let heads = [
        (ASKS_FILE, "t_s\tx\ty\tz\tin_vehicle\tkind\tnearest_known_m\tlead_m\tlead_s\tkey\n"),
        (SLOW_FILE, "t_s\tms\thow\ton_title_thread\tx\ty\tz\tkey\tname\n"),
        (
            TIMELINE_FILE,
            "t_s\tframe\tfps\tx\ty\tz\tin_vehicle\tasked\theld_graphics\theld_compute\tused\talways\thalf\treleased\tgraved\tback_ready\tback_late\tready\tlate\tnot_ahead\tprivate_gb\n",
        ),
    ];
    for (file, head) in heads {
        let _ = std::fs::write(dir.join(file), head);
    }
    LISTS_BEGUN.store(true, Relaxed);
}

/// Whether this run's lists were started ([`begin_lists`]): only then is
/// `chunk-asks.tsv` this run's, for [`autolearn`].
static LISTS_BEGUN: AtomicBool = AtomicBool::new(false);

fn append(file: &str, rows: &[String]) {
    let Some(dir) = super::blobs::dir() else { return };
    if rows.is_empty() {
        return;
    }
    let text: String = rows.concat();
    let _ = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(file))
        .and_then(|mut f| f.write_all(text.as_bytes()));
}

/// Writes the rows gathered since the last call.
fn flush() {
    let asks = std::mem::take(&mut *ASKS.lock().unwrap_or_else(|e| e.into_inner()));
    append(ASKS_FILE, &asks);
    let slow = std::mem::take(&mut *SLOW.lock().unwrap_or_else(|e| e.into_inner()));
    append(SLOW_FILE, &slow);
}

/// Every asked pipeline's use (`chunk-usage.tsv`, written whole).
fn write_usage() {
    let Some(dir) = super::blobs::dir() else { return };
    let now = crate::frame::current();
    let cells: HashMap<String, usize> =
        with_library(|lib| lib.key_cells.iter().map(|(k, v)| (k.clone(), v.len())).collect()).unwrap_or_default();
    let mut text = String::from("key\tname\tcompute\tframes_used\tframes_since_first\tshare\tlast_ago\tlibrary_cells\theld\treleased\n");
    for u in super::make::usage() {
        let since = now.saturating_sub(u.first).max(1);
        let ago = if u.last == u64::MAX { String::new() } else { now.saturating_sub(u.last).to_string() };
        text.push_str(&format!(
            "{}\t{}\t{}\t{}\t{since}\t{:.3}\t{ago}\t{}\t{}\t{}\n",
            u.key,
            u.name.replace(['\t', '\n'], " "),
            u8::from(u.compute),
            u.frames_used,
            (u.frames_used as f64 / since as f64).min(1.0),
            cells.get(&u.key).copied().unwrap_or(0),
            u8::from(u.held),
            u.released,
        ));
    }
    let _ = std::fs::write(dir.join(USAGE_FILE), text);
}

/// Releases what is idle and out of range of `p` ([`release_on`]).
fn release(p: [f32; 3], car: bool) {
    let keep_r = if car { RELEASE_CAR_M } else { RELEASE_FOOT_M };
    let now = crate::frame::current();
    let general: HashSet<String> = with_general(|g| g.keys.clone());
    let mut share = Vec::new();
    // The Atlas's keys within the keep range: one of them is still wanted here.
    let atlas_near = atlas().map(|a| (a, a.within(p, keep_r)));
    let mut run = |lib: Option<&Library>| {
        let mut keep = |key: &str, frames_used: u64, first: u64| -> bool {
            if general.contains(key) {
                return true;
            }
            let in_atlas = atlas_near.as_ref().and_then(|(a, near)| a.index.get(key).map(|k| near.contains(k)));
            let cells = lib.and_then(|lib| lib.key_cells.get(key));
            if cells.is_none() && in_atlas.is_none() {
                // Neither the library nor the Atlas has it: nothing would make it ahead again.
                return true;
            }
            let since = now.saturating_sub(first);
            if since >= IDLE_FRAMES && frames_used * 2 >= since {
                share.push(key.to_owned());
                return true;
            }
            in_atlas == Some(true) || cells.is_some_and(|cells| cells.iter().any(|c| horizontal(*c, p) < keep_r))
        };
        super::make::release_idle(&mut keep, IDLE_FRAMES)
    };
    let released = if atlas_only() { run(None) } else { with_library(|lib| run(Some(lib))).unwrap_or_default() };
    for key in share {
        general_add(&key, 2);
    }
    // Handed over and never asked for, out of range now: off the queue or
    // released, and out of the budget (budget fix: before, only released
    // ones left `AHEAD`, which in one run filled up at 150 s and nothing was
    // made ahead for the rest of the drive).
    let dropped = {
        let near_lib: HashSet<String> = with_library(|lib| {
            lib.key_cells
                .iter()
                .filter(|(_, cells)| cells.iter().any(|c| horizontal(*c, p) < keep_r))
                .map(|(k, _)| k.clone())
                .collect()
        })
        .unwrap_or_default();
        let mut ahead = AHEAD.lock().unwrap_or_else(|e| e.into_inner());
        let mut dropped = 0u64;
        if let Some(ahead) = ahead.as_mut() {
            ahead.retain(|key, (at, _)| {
                let d = ((at[0] - p[0]).powi(2) + (at[1] - p[1]).powi(2)).sqrt();
                if d < keep_r || general.contains(key) || near_lib.contains(key) {
                    return true;
                }
                let in_atlas =
                    atlas_near.as_ref().is_some_and(|(a, near)| a.index.get(key).is_some_and(|k| near.contains(k)));
                if in_atlas || !super::make::drop_ahead(key) {
                    return true;
                }
                dropped += 1;
                false
            });
        }
        dropped
    };
    if dropped > 0 {
        DROPPED_AHEAD.fetch_add(dropped, Relaxed);
        tracing::info!(
            dropped,
            dropped_total = DROPPED_AHEAD.load(Relaxed),
            x = format_args!("{:.0}", p[0]),
            y = format_args!("{:.0}", p[1]),
            "pipeline chunks: made ahead and never asked for, out of range: dropped"
        );
    }
    if released.is_empty() {
        return;
    }
    RELEASED.fetch_add(released.len() as u64, Relaxed);
    if let Some(ahead) = AHEAD.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        for key in &released {
            ahead.remove(key);
        }
    }
    tracing::info!(
        released = released.len(),
        released_total = RELEASED.load(Relaxed),
        x = format_args!("{:.0}", p[0]),
        y = format_args!("{:.0}", p[1]),
        "pipeline chunks: released out of range"
    );
}

/// Appends the pairs not on disk yet, the general keys, and what this run
/// learned (Atlas L11, [`autolearn`]); with the other lists' save
/// (`blobs::save_created`) and every 30 s.
pub(crate) fn save() {
    if !on() {
        return;
    }
    let Some(dir) = super::blobs::dir() else { return };
    flush();
    save_general(dir);
    autolearn(dir);
    let fresh = with_library(|lib| std::mem::take(&mut lib.fresh)).unwrap_or_default();
    if fresh.is_empty() {
        return;
    }
    let mut text = String::new();
    for ((x, y, z), key) in &fresh {
        text.push_str(&format!("{x} {y} {z} {key}\n"));
    }
    let written = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(FILE))
        .and_then(|mut f| f.write_all(text.as_bytes()));
    if let Err(e) = written {
        tracing::warn!(error = %e, "pipeline chunks: library not saved");
        with_library(|lib| lib.fresh.extend(fresh));
    }
}

/// Appends the general keys not on disk yet (`key why` per line).
fn save_general(dir: &std::path::Path) {
    let fresh = with_general(|g| std::mem::take(&mut g.fresh));
    if fresh.is_empty() {
        return;
    }
    let mut text = String::new();
    for (key, why) in &fresh {
        text.push_str(&format!("{key} {why}\n"));
    }
    let written = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(GENERAL_FILE))
        .and_then(|mut f| f.write_all(text.as_bytes()));
    if let Err(e) = written {
        tracing::warn!(error = %e, "pipeline chunks: general pipelines not saved");
        with_general(|g| g.fresh.extend(fresh));
    }
}

/// The keys of `chunk-asks.tsv` rows (`asks`, with its header) a run asked
/// for and did not have ready (`not_ahead`, `late`), 32 hex digits, not in
/// `known`, each once, in their order.
fn fold_asks(asks: &str, known: &HashSet<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for row in asks.lines().skip(1) {
        let parts: Vec<&str> = row.split('\t').collect();
        if parts.len() < 10 {
            continue;
        }
        let (kind, key) = (parts[5].trim(), parts[9].trim());
        let hex32 = key.len() == 32 && key.bytes().all(|b| b.is_ascii_hexdigit());
        if matches!(kind, "not_ahead" | "late") && hex32 && !known.contains(key) && seen.insert(key.to_owned()) {
            out.push(key.to_owned());
        }
    }
    out
}

/// Keys [`autolearn`] appended in this run.
static LEARNED: Mutex<Option<HashSet<String>>> = Mutex::new(None);
static LEARNED_N: AtomicU64 = AtomicU64::new(0);

/// Atlas L11, automatic learning, native (the package's
/// `tools/atlas_autolearn.py`, run after the title exits): the keys this
/// run's `chunk-asks.tsv` has as `not_ahead` or `late` are folded into
/// `chunk-general.txt` (`key autolearn`), so the next start makes them at
/// its menu ([`ahead_general`]). This run's own general set is left as it
/// is (they take effect from the next start, as with the package's tool).
/// The title is often ended by force: done at every save, not only at the
/// exit.
fn autolearn(dir: &std::path::Path) {
    if !LISTS_BEGUN.load(Relaxed) {
        return;
    }
    let mut learned = LEARNED.lock().unwrap_or_else(|e| e.into_inner());
    let learned = learned.get_or_insert_with(HashSet::new);
    let Ok(asks) = std::fs::read_to_string(dir.join(ASKS_FILE)) else { return };
    let general_path = dir.join(GENERAL_FILE);
    let mut known = std::fs::read_to_string(&general_path).map(|t| general_keys(&t)).unwrap_or_default();
    known.extend(learned.iter().cloned());
    let new = fold_asks(&asks, &known);
    if new.is_empty() {
        return;
    }
    let text: String = new.iter().map(|k| format!("{k} autolearn\n")).collect();
    let written = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&general_path)
        .and_then(|mut f| f.write_all(text.as_bytes()));
    match written {
        Ok(()) => {
            LEARNED_N.fetch_add(new.len() as u64, Relaxed);
            tracing::info!(
                new = new.len(),
                this_run = LEARNED_N.load(Relaxed),
                "pipeline chunks: keys not ready at their first ask added to chunk-general.txt for the next start (Atlas L11)"
            );
            learned.extend(new);
        }
        Err(e) => tracing::warn!(error = %e, "pipeline chunks: chunk-general.txt not appended to (Atlas L11)"),
    }
}

/// A pipeline made ahead was made (by a worker).
pub(super) fn made_ahead() {
    MADE_AHEAD.fetch_add(1, Relaxed);
}

/// Where the player is, and whether in a vehicle; `None` at the menu, while
/// the world loads, or when it cannot be read (the app's, [`install`]).
pub type PositionSource = fn() -> Option<([f32; 3], bool)>;

fn cell_of(p: [f32; 3]) -> Cell {
    crate::place::cell_of(p)
}

/// The position `source` gives, if it is a sane one.
fn position(source: PositionSource) -> Option<([f32; 3], bool)> {
    let (p, car) = source()?;
    let sane = p.iter().all(|v| v.is_finite() && v.abs() < 50_000.0) && p.iter().any(|v| *v != 0.0);
    sane.then_some((p, car))
}

/// Starts the chunks (`LARP_CHUNKS=1`, or `LARP_CHUNKS_ACTIVE=1` for the
/// lists alone, or a part that works by place) with the player's position
/// from `source`, once the title's image is mapped.
pub fn install(source: PositionSource) {
    if !on() && !active_on() && !crate::place::wanted() {
        return;
    }
    if T0.set(Instant::now()).is_err() {
        return;
    }
    if on() || active_on() {
        begin_lists();
    }
    let chunks = on() && super::make::chunks_take_over();
    if !chunks && !active_on() && !crate::place::wanted() {
        return;
    }
    let spawned = std::thread::Builder::new().name("larp-chunks".into()).spawn(move || run(source, chunks));
    match spawned {
        Ok(_) => tracing::info!(
            chunks,
            release = release_on(),
            active_lists = active_on(),
            budget = budget(),
            atlas = atlas_on(),
            library_less = atlas_only(),
            "pipeline chunks: on (beta); near ring 50 m on foot / 100 m in a vehicle, far ring 100 m / 150 m"
        ),
        Err(e) => tracing::warn!(error = %e, "pipeline chunks: no thread"),
    }
}

fn run(source: PositionSource, chunks: bool) {
    // SAFETY: a plain call on our own thread.
    unsafe {
        use windows::Win32::System::Threading::*;
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
    let mut last_cell: Option<(Cell, bool, Option<Cell>)> = None;
    let mut last_said = Instant::now() - Duration::from_secs(10);
    let mut last_report = Instant::now();
    let mut last_pos: Option<([f32; 3], Instant)> = None;
    let mut last_rescan = Instant::now();
    let mut warmed_last = false;
    let mut last_saved = Instant::now();
    let mut last_flush = Instant::now();
    let mut last_window = Instant::now();
    let mut window_frame = crate::frame::current();
    let mut window_prev: HashMap<usize, u64> = HashMap::new();
    let mut last_usage = Instant::now();
    let mut last_release = Instant::now();
    let mut last_learned_saved = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(250));
        if last_flush.elapsed() >= Duration::from_secs(2) {
            last_flush = Instant::now();
            flush();
        }
        if active_on() && last_window.elapsed() >= Duration::from_secs(10) {
            let secs_w = last_window.elapsed().as_secs_f64();
            last_window = Instant::now();
            let frame = crate::frame::current();
            let frames = frame.saturating_sub(window_frame);
            window_frame = frame;
            timeline_row(frame, frames, secs_w, &mut window_prev);
        }
        if active_on() && last_usage.elapsed() >= Duration::from_secs(60) {
            last_usage = Instant::now();
            write_usage();
        }
        if !chunks {
            // The lists and the other parts only: the position for them.
            crate::place::publish(if super::make::holding() { None } else { position(source) });
            crate::texplaces::tick();
            continue;
        }
        if super::make::holding() {
            crate::place::publish(None);
            // At the menu: the cells around where the last run ended, where
            // its save most likely starts the next.
            if !warmed_last && super::make::listed_queued() {
                warmed_last = true;
                // The general ones first: needed wherever the save starts.
                ahead_general();
                if let Some(p) = read_last() {
                    ahead(p, false, "the last run's position, at the menu");
                }
            }
            continue;
        }
        let now = Instant::now();
        let got = position(source);
        if !STARTED.load(Relaxed) && got.is_some() {
            STARTED.store(true, Relaxed);
            let _ = ENTERED.set(Instant::now());
            with_library(|_| ());
        }
        crate::place::publish(got);
        crate::texplaces::tick();
        if now - last_said >= Duration::from_secs(2) {
            last_said = now;
            match got {
                Some((p, car)) => {
                    let speed = last_pos.map_or(0.0, |(q, at): ([f32; 3], Instant)| {
                        let d = ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt();
                        d / (now - at).as_secs_f32().max(0.001)
                    });
                    last_pos = Some((p, now));
                    let c = cell_of(p);
                    tracing::debug!(
                        x = format_args!("{:.1}", p[0]),
                        y = format_args!("{:.1}", p[1]),
                        z = format_args!("{:.1}", p[2]),
                        in_vehicle = car,
                        speed_m_s = format_args!("{speed:.1}"),
                        cell = format_args!("{},{},{}", c.0, c.1, c.2),
                        "pipeline chunks: player"
                    );
                }
                None => tracing::debug!("pipeline chunks: player position not readable"),
            }
        }
        if now - last_report >= Duration::from_secs(30) {
            last_report = now;
            report();
        }
        let Some((p, car)) = got else { continue };
        learn_again(p);
        if now - last_saved >= Duration::from_secs(5) {
            last_saved = now;
            save_last(p);
        }
        // The title is often ended by force: keep what was learned on disk.
        if now - last_learned_saved >= Duration::from_secs(30) {
            last_learned_saved = now;
            save();
        }
        if release_on() && now - last_release >= Duration::from_secs(5) {
            last_release = now;
            release(p, car);
        }
        let here = crate::place::now();
        let lead = here.and_then(|n| n.lead);
        let c = cell_of(p);
        let lead_cell = here.and_then(|n| n.lead_cell);
        // A new cell (or the point ahead in one), or a while in one (pipelines noted since, by this run).
        if last_cell == Some((c, car, lead_cell)) && now - last_rescan < Duration::from_secs(5) {
            continue;
        }
        last_cell = Some((c, car, lead_cell));
        last_rescan = now;
        ahead_led(p, car, lead, "moved");
    }
}

/// Hands the pipelines of the cells around `p` to the workers.
fn ahead(p: [f32; 3], car: bool, why: &str) {
    ahead_led(p, car, None, why);
}

/// [`ahead`], with the rings laid around `p + lead` too (`crate::place`): a
/// cell is near or far by the nearer of the two, and comes after those at
/// the same distance from the player by half the lead.
fn ahead_led(p: [f32; 3], car: bool, lead: Option<[f32; 2]>, why: &str) {
    let (near, far) = if car { (100.0f32, 150.0f32) } else { (50.0, 100.0) };
    let c = cell_of(p);
    let reach = (far / CELL_XY).ceil() as i32 + 1;
    let q = lead.map(|l| [p[0] + l[0], p[1] + l[1], p[2]]);
    let lead_len = lead.map_or(0.0, |l| l[0].hypot(l[1]));
    // The cells to look at: around the player and the point ahead.
    let (lo, hi) = match q {
        Some(q) => {
            let qc = cell_of(q);
            ((c.0.min(qc.0) - reach, c.1.min(qc.1) - reach), (c.0.max(qc.0) + reach, c.1.max(qc.1) + reach))
        }
        None => ((c.0 - reach, c.1 - reach), (c.0 + reach, c.1 + reach)),
    };
    // (sort distance, near), or None past the far ring of both.
    let place = |cell: Cell| -> Option<(f32, bool)> {
        let d = horizontal(cell, p);
        let dq = q.map_or(f32::INFINITY, |q| horizontal(cell, q));
        let pad = CELL_XY * 0.71;
        if d.min(dq) > far + pad {
            return None;
        }
        Some((d.min(dq + lead_len * 0.5), d.min(dq) <= near + pad))
    };
    // (cell, near) by distance from the player to the cell's middle.
    let mut wanted: Vec<(f32, bool, Vec<String>)> = Vec::new();
    // Library-less (`LARP_CHUNKS_ATLAS=only`): `with_library` gives nothing.
    with_library(|lib| {
        for x in lo.0..=hi.0 {
            for y in lo.1..=hi.1 {
                let Some((d, is_near)) = place((x, y, 0)) else { continue };
                // Floors above and below: two either way near, one far.
                let dz = if is_near { 2 } else { 1 };
                for z in -dz..=dz {
                    if let Some(keys) = lib.cells.get(&(x, y, c.2 + z)) {
                        wanted.push((d + z.unsigned_abs() as f32 * CELL_Z, is_near, keys.iter().cloned().collect()));
                    }
                }
            }
        }
    });
    // The Atlas's keys of the same cells (all floors: its cells are x, y only),
    // after the library's at the same distance.
    let mut atlas_keys = 0usize;
    if let Some(a) = atlas() {
        let mut ids = Vec::new();
        for x in lo.0..=hi.0 {
            for y in lo.1..=hi.1 {
                let Some((d, is_near)) = place((x, y, 0)) else { continue };
                ids.clear();
                a.cell_keys((x, y), &mut ids);
                if ids.is_empty() {
                    continue;
                }
                atlas_keys += ids.len();
                wanted.push((d + 0.01, is_near, ids.iter().map(|&k| a.keys[k as usize].clone()).collect()));
            }
        }
    }
    wanted.sort_by(|a, b| a.0.total_cmp(&b.0));
    let cells = wanted.len();
    let [mut near_new, mut far_new, mut known, mut made, mut unknown] = [0u32; 5];
    let mut full = false;
    {
        let mut ahead = AHEAD.lock().unwrap_or_else(|e| e.into_inner());
        let ahead = ahead.get_or_insert_with(HashMap::new);
        let at = Instant::now();
        'cells: for (_, is_near, keys) in wanted {
            for key in keys {
                if ahead.contains_key(&key) {
                    known += 1;
                    continue;
                }
                if ahead.len() >= budget() {
                    full = true;
                    break 'cells;
                }
                match super::make::ahead(&key, is_near) {
                    Ahead::Queued => {
                        ahead.insert(key, (p, at));
                        QUEUED_AHEAD.fetch_add(1, Relaxed);
                        if is_near { near_new += 1 } else { far_new += 1 }
                    }
                    Ahead::Made => made += 1,
                    Ahead::Unknown => unknown += 1,
                }
            }
        }
    }
    UNKNOWN_KEYS.fetch_add(u64::from(unknown), Relaxed);
    if near_new + far_new > 0 || full {
        tracing::info!(
            why,
            x = format_args!("{:.0}", p[0]),
            y = format_args!("{:.0}", p[1]),
            z = format_args!("{:.0}", p[2]),
            in_vehicle = car,
            lead_m = format_args!("{lead_len:.0}"),
            cells_with_pipelines = cells,
            atlas_keys_around = atlas_keys,
            queued_near = near_new,
            queued_far = far_new,
            queued_before = known,
            made_already = made,
            not_listed = unknown,
            budget_full = full,
            "pipeline chunks: ahead"
        );
    }
}

const LAST_FILE: &str = "chunk-last-position.txt";

/// The last position of the run, for the next start's menu ([`run`]).
fn save_last(p: [f32; 3]) {
    if let Some(dir) = super::blobs::dir() {
        let _ = std::fs::write(dir.join(LAST_FILE), format!("{} {} {}\n", p[0], p[1], p[2]));
    }
}

fn read_last() -> Option<[f32; 3]> {
    let text = std::fs::read_to_string(super::blobs::dir()?.join(LAST_FILE)).ok()?;
    let v: Vec<f32> = text.split_ascii_whitespace().filter_map(|t| t.parse().ok()).collect();
    (v.len() == 3 && v.iter().all(|f| f.is_finite())).then(|| [v[0], v[1], v[2]])
}

fn report() {
    let (cells, pairs) = with_library(|lib| (lib.cells.len(), lib.keys)).unwrap_or((0, 0));
    tracing::info!(
        library_cells = cells,
        library_pairs = pairs,
        noted_this_run = NOTED.load(Relaxed),
        queued_ahead = QUEUED_AHEAD.load(Relaxed),
        made_ahead = MADE_AHEAD.load(Relaxed),
        keys_not_listed = UNKNOWN_KEYS.load(Relaxed),
        first_uses_ready = HITS.load(Relaxed),
        first_uses_ahead_not_ready = LATE.load(Relaxed),
        first_uses_not_ahead = MISSES.load(Relaxed),
        first_uses_made_otherwise = MADE_OTHERWISE.load(Relaxed),
        first_uses_without_position = NO_POSITION.load(Relaxed),
        released_out_of_range = RELEASED.load(Relaxed),
        dropped_ahead_out_of_range = DROPPED_AHEAD.load(Relaxed),
        asked_again_after_release_ready = BACK_READY.load(Relaxed),
        asked_again_after_release_late = BACK_LATE.load(Relaxed),
        noted_again = NOTED_AGAIN.load(Relaxed),
        general = with_general(|g| g.keys.len()),
        general_new_entry = GENERAL_NEW[0].load(Relaxed),
        general_new_spread = GENERAL_NEW[1].load(Relaxed),
        general_new_share = GENERAL_NEW[2].load(Relaxed),
        general_new_late_after_release = GENERAL_NEW[3].load(Relaxed),
        autolearned = LEARNED_N.load(Relaxed),
        held_ahead = AHEAD.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(0, HashMap::len),
        private_gb = format_args!("{:.2}", crate::host::private_resident() as f64 / 1e9),
        budget = budget(),
        "pipeline chunks: since the start"
    );
}

/// One row of `chunk-timeline.tsv`: the window of `frames` frames over
/// `secs_w` seconds that ends at `frame`.
fn timeline_row(frame: u64, frames: u64, secs_w: f64, prev: &mut HashMap<usize, u64>) {
    let w = super::make::window(prev, frames);
    let pos = crate::place::player();
    let (x, y, z, car) = pos.map_or((String::new(), String::new(), String::new(), String::new()), |(p, c)| {
        (format!("{:.1}", p[0]), format!("{:.1}", p[1]), format!("{:.1}", p[2]), u8::from(c).to_string())
    });
    let row = format!(
        "{:.1}\t{frame}\t{:.1}\t{x}\t{y}\t{z}\t{car}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.2}\n",
        secs(),
        frames as f64 / secs_w.max(0.001),
        w.asked,
        w.held[0],
        w.held[1],
        w.used,
        w.always,
        w.half,
        RELEASED.load(Relaxed),
        super::make::graved(),
        BACK_READY.load(Relaxed),
        BACK_LATE.load(Relaxed),
        HITS.load(Relaxed),
        LATE.load(Relaxed),
        MISSES.load(Relaxed),
        crate::host::private_resident() as f64 / 1e9,
    );
    append(TIMELINE_FILE, &[row]);
}

#[cfg(test)]
mod tests {
    use super::*;

    const K1: &str = "0123456789abcdef0123456789abcdef";
    const K2: &str = "fedcba9876543210fedcba9876543210";
    const K3: &str = "00000000000000000000000000000001";

    #[test]
    fn atlas_tables_parse_and_cells_give_their_keys() {
        let effects = format!("e 0 p {K1}\ne 0 s {K2}\ne 1 p {K3}\njunk line\ne x p {K1}\n");
        let cells = "c 0 0 0 -\nc 1 0 - 1\nc 2 0 0 1\n";
        let a = Atlas::parse(&effects, cells);
        assert_eq!(a.keys.len(), 3);
        assert_eq!(a.cells.len(), 3);
        let mut out = Vec::new();
        a.cell_keys((0, 0), &mut out);
        // Fragments / boned: both variants of effect 0.
        let keys: HashSet<&str> = out.iter().map(|&k| a.keys[k as usize].as_str()).collect();
        assert_eq!(keys, HashSet::from([K1, K2]));
        out.clear();
        a.cell_keys((1, 0), &mut out);
        // Plain drawables: the non-skinned passes alone.
        assert_eq!(out.iter().map(|&k| a.keys[k as usize].as_str()).collect::<Vec<_>>(), vec![K3]);
        out.clear();
        a.cell_keys((9, 9), &mut out);
        assert!(out.is_empty());
        // Within 10 m of cell (0, 0)'s middle: that cell only.
        let near = a.within([12.5, 12.5, 0.0], 10.0);
        assert!(near.contains(&a.index[K1]) && near.contains(&a.index[K2]));
        // Within 60 m: cells 1 and 2 too.
        let wide = a.within([12.5, 12.5, 0.0], 60.0);
        assert!(wide.contains(&a.index[K3]));
    }

    #[test]
    fn autolearn_folds_not_ahead_and_late_keys_once() {
        let head = "t_s\tx\ty\tz\tin_vehicle\tkind\tnearest_known_m\tlead_m\tlead_s\tkey\n";
        let row = |kind: &str, key: &str| format!("1.00\t0.0\t0.0\t0.0\t0\t{kind}\t\t\t\t{key}\n");
        let asks = format!(
            "{head}{}{}{}{}{}{}",
            row("not_ahead", K1),
            row("ready", K2),
            row("late", K3),
            row("not_ahead", K1),
            row("late", "nothex"),
            row("made_otherwise", "ffffffffffffffffffffffffffffffff"),
        );
        assert_eq!(fold_asks(&asks, &HashSet::new()), vec![K1.to_owned(), K3.to_owned()]);
        let known = general_keys(&format!("{K1} entry\n{K2}\n"));
        assert_eq!(fold_asks(&asks, &known), vec![K3.to_owned()]);
        // The header alone, or short rows: nothing.
        assert!(fold_asks(head, &HashSet::new()).is_empty());
        assert!(fold_asks(&format!("{head}1\t2\tnot_ahead\n"), &HashSet::new()).is_empty());
    }

    #[test]
    fn spread_needs_cells_far_apart() {
        assert!(!spread(&[(0, 0, 0)]));
        assert!(!spread(&[(0, 0, 0), (1, 1, 0)]));
        assert!(spread(&[(0, 0, 0), (4, 0, 0)]));
        assert!(spread(&[(0, 0, 0), (3, 3, 2)]));
    }
}
