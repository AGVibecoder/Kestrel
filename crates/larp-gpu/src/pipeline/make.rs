//! Host pipelines are made by workers, from the start on: every pipeline
//! the list of an earlier run names ([`listed`], `super::created`) and
//! every one the title creates is queued at once, and the title is kept at
//! its menu until the queue is empty ([`holding_input`]), with the count
//! across the top of the picture ([`progress`]). Translating a shader and
//! the host driver's compile take from milliseconds to seconds each, and
//! the title draws with any of its 84,000 pipelines with no word before:
//! made at the first draw, each held the title's thread for its making
//! (one run: 1,050 first uses in 19 minutes of driving, 809 made by
//! title threads).
//!
//! A draw or dispatch whose pipeline is still not made (a first run has no
//! list, and the title creates its second batch 23 s before its world)
//! asks for it ahead of the queue and waits ([`ready`]).
//!
//! A graphics pipeline made before any draw asked for it is released as
//! soon as it is made ([`Pending::make`]): what its making leaves is its
//! cached blob on disk (`super::blobs`), compiled if the host had none or
//! refused the one it had, and the first draw with it makes it again from
//! that blob, in milliseconds, on the thread that asks ([`claim`]). Kept
//! alive, each of the 95,000 held its own cache of the driver's code and
//! its SPIR-V in the host's memory for the whole run (11.7 GB resident in
//! one run, the size of the blobs on disk), for the few thousand a
//! session draws with.
//!
//! A compute pipeline is kept from its making on, as the title holds its
//! own: it creates each of its few thousand before its world. They are the
//! slowest to make again from a blob, a thread that dispatches with one not
//! made makes it itself, and a dispatch dropped meanwhile loses what later
//! passes and frames read ([`Pending::lasting`]). With `LARP_DEFER_CACHED_COMPUTE=1`
//! and a supported title watchdog, an existing cached compute pipeline is
//! loaded on first dispatch. Newly compiled compute pipelines stay resident.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::Shader;
use super::host::{GraphicsState, HostPipeline};

/// A pipeline's host pipeline once made (`None` inside: it cannot be made),
/// set once and read without a lock by every draw ([`ready`]). The pipeline
/// chunk loader (`super::chunks`, `LARP_CHUNKS=1`; Atlas Package v2.2,
/// GPL-3.0-or-later) can take a made one back ([`release_idle`],
/// [`drop_ahead`]): it goes to [`GRAVE`], where it outlives every list
/// recorded with it, and the pipeline stands as not made, to be made again
/// at its next ask. Without the chunks nothing is ever taken: as a
/// `OnceLock`.
struct Made(std::sync::atomic::AtomicPtr<Option<HostPipeline>>);

impl Made {
    const fn new() -> Made {
        Made(std::sync::atomic::AtomicPtr::new(std::ptr::null_mut()))
    }

    fn get(&self) -> Option<&Option<HostPipeline>> {
        let at = self.0.load(Ordering::Acquire);
        // SAFETY: a box of ours ([`Made::set`]); one taken ([`Made::take`])
        // is kept in [`GRAVE`] long past any use of a reference given out.
        (!at.is_null()).then(|| unsafe { &*at })
    }

    /// Sets it, unless it is set already (then `made` is let go).
    fn set(&self, made: Option<HostPipeline>) {
        let at = Box::into_raw(Box::new(made));
        if self
            .0
            .compare_exchange(std::ptr::null_mut(), at, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            // SAFETY: ours, just made and not handed out.
            drop(unsafe { Box::from_raw(at) });
        }
    }

    /// Takes it back (the chunks' release): it stands as not made.
    fn take(&self) -> Option<Box<Option<HostPipeline>>> {
        let at = self.0.swap(std::ptr::null_mut(), Ordering::AcqRel);
        // SAFETY: a box of ours, no longer reachable through `self`.
        (!at.is_null()).then(|| unsafe { Box::from_raw(at) })
    }
}

impl Drop for Made {
    fn drop(&mut self) {
        drop(self.take());
    }
}

/// What a host pipeline is made from, and the host pipeline once made.
pub(crate) struct Pending {
    shaders: Vec<Arc<Shader>>,
    pub(crate) graphics: Option<Box<GraphicsState>>,
    queue_state: AtomicU8,
    made: Made,
    /// Handed to the workers by the chunk loader ([`ahead`]): kept when made,
    /// though nothing asked for it yet.
    resident: AtomicBool,
    /// Times counted in [`WAITING`] and not counted out yet (queued for the
    /// hold and the progress; one the chunks made ahead is not, [`ahead`]).
    counted: AtomicU32,
    /// With the chunks or their lists on ([`tracking`]): the last frame a
    /// draw or dispatch asked for it (`u64::MAX` never), in how many frames,
    /// how often it was released ([`release_idle`]), and whether it was
    /// released since its last ask.
    last_used: AtomicU64,
    frames_used: AtomicU64,
    released: AtomicU64,
    back: AtomicBool,
    /// What identifies it across runs (shader containers and state).
    key: String,
    /// The frame a draw or dispatch first asked for it in ([`first_ask`]).
    asked: AtomicU64,
    /// It was made with nothing asking for it and released
    /// ([`Pending::make`]): the title's creation of it queues it no more
    /// ([`queue`]), the first draw or dispatch with it does.
    warmed: AtomicBool,
    /// Draws and dispatches dropped while it was being made: how many, the
    /// first and the last frame ([`note_dropped`]).
    #[cfg(feature = "diagnostics")]
    dropped: Mutex<Option<(u64, u64, u64)>>,
    /// The quad mask variant of this one's pipeline ([`Pending::quad_of`]),
    /// made with its graphics state.
    base: Option<Arc<Pending>>,
}

/// `LARP_PIPELINE_BUILD_ALL=1`: every listed pipeline is created at the
/// menu, also those with a blob, to fill the driver's shader cache.
fn build_all() -> bool {
    static ON: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        let on = std::env::var("LARP_PIPELINE_BUILD_ALL").is_ok_and(|v| matches!(v.trim(), "1" | "on"));
        if on {
            tracing::info!(
                "pipelines: every listed pipeline is created at the menu, also those with a blob \
                 (LARP_PIPELINE_BUILD_ALL): fills the driver's shader cache"
            );
        }
        on
    });
    *ON
}

/// `LARP_PIPELINE_KEEP_ALL=1` (the launcher's compile-all): every listed
/// pipeline is created at the menu and kept in memory, none released, so
/// no draw in play makes one from its blob. Costs host memory (one run
/// kept all: 11.7 GB resident) and a longer menu hold.
fn keep_all() -> bool {
    static ON: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        let on = std::env::var("LARP_PIPELINE_KEEP_ALL").is_ok_and(|v| matches!(v.trim(), "1" | "on"));
        if on {
            tracing::info!(
                "pipelines: every listed pipeline is created at the menu and kept in memory \
                 (LARP_PIPELINE_KEEP_ALL): all known recipes retained"
            );
        }
        on
    });
    *ON
}

// SAFETY: D3D12 objects are free-threaded; the graphics state (whose input
// elements point into its own names) is only read after creation.
unsafe impl Send for Pending {}
// SAFETY: as above.
unsafe impl Sync for Pending {}

impl Pending {
    pub(crate) fn new(shaders: Vec<Arc<Shader>>, graphics: Option<Box<GraphicsState>>) -> Pending {
        let key = key_of(shaders.iter().map(|s| (s.stage, s.hash.as_str())), graphics.as_deref());
        Pending {
            shaders,
            graphics,
            queue_state: AtomicU8::new(NOT_QUEUED),
            made: Made::new(),
            resident: AtomicBool::new(false),
            counted: AtomicU32::new(0),
            last_used: AtomicU64::new(u64::MAX),
            frames_used: AtomicU64::new(0),
            released: AtomicU64::new(0),
            back: AtomicBool::new(false),
            key,
            asked: AtomicU64::new(u64::MAX),
            warmed: AtomicBool::new(false),
            #[cfg(feature = "diagnostics")]
            dropped: Mutex::new(None),
            base: None,
        }
    }

    /// What the quad mask variant of `base`'s host pipeline is made from
    /// (`super::quad_pipeline`): the same shaders and graphics state, and a key
    /// of its own.
    pub(crate) fn quad_of(base: &Arc<Pending>) -> Pending {
        Pending {
            shaders: base.shaders.clone(),
            graphics: None,
            queue_state: AtomicU8::new(NOT_QUEUED),
            made: Made::new(),
            resident: AtomicBool::new(false),
            counted: AtomicU32::new(0),
            last_used: AtomicU64::new(u64::MAX),
            frames_used: AtomicU64::new(0),
            released: AtomicU64::new(0),
            back: AtomicBool::new(false),
            key: quad_key(&base.key),
            asked: AtomicU64::new(u64::MAX),
            warmed: AtomicBool::new(false),
            #[cfg(feature = "diagnostics")]
            dropped: Mutex::new(None),
            base: Some(base.clone()),
        }
    }

    /// What identifies it across runs ([`key_of`]).
    pub(crate) fn key(&self) -> &str {
        &self.key
    }

    /// Makes the host pipeline, and keeps it if it is a compute pipeline,
    /// if a draw has asked for it or if it cannot be made (which is kept
    /// as the answer); a graphics pipeline nothing has asked for is
    /// released, its blob on disk, and stands as not queued again. That
    /// choice is made under the queue's lock, where a first ask queues it
    /// ([`start`]): an ask before the choice is seen by it, and one after
    /// finds the pipeline not queued.
    fn make(&self) {
        stop_if_exhausted();
        if self.made.get().is_some() {
            return;
        }
        if let Some(why) = left_out(&self.shaders) {
            tracing::info!(pipeline = %self.key, reason = why, "pipeline: left out");
            let _ = self.made.set(None);
            let (lock, done) = &DONE;
            let _held = lock.lock().unwrap_or_else(|e| e.into_inner());
            done.notify_all();
            return;
        }
        let host = || match &self.base {
            None => HostPipeline::new(&self.shaders, self.graphics.as_deref(), false),
            Some(base) => {
                let made = HostPipeline::new(&self.shaders, base.graphics.as_deref(), true);
                if let Some(p) = &made {
                    tracing::debug!(shaders = ?self.shaders, pixel_stage_added = p.quad_stage, "quad mask variant: made");
                    #[cfg(feature = "diagnostics")]
                    crate::draw::quad_variant_made(p.quad_stage);
                }
                made
            }
        };
        // A graphics pipeline nothing has asked for is made only for its
        // blob (released below), so not at all when its blob is there
        // already (`super::blobs::unless_on_disk`): at a start after the
        // first, the listed ones were all read and created from their blobs
        // and released again, 102,687 in 43 to 47 s of the menu's hold
        // (two runs: 17 GB of blobs read). A draw asking for it
        // since makes it now; one asking later finds it released.
        // Only defer a cached compute pipeline when dispatch is guaranteed to wait.
        // The heartbeat may not yet be installed when the first warm-up workers start.
        static DEFER_COMPUTE: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
            std::env::var("LARP_DEFER_CACHED_COMPUTE").as_deref() == Ok("1")
        });
        // `LARP_PIPELINE_BUILD_ALL=1`: none is passed over for its blob, so
        // every listed pipeline is created (from its blob) and released at
        // the menu. On AMD a blob only names an entry of the driver's own
        // shader cache, which is kept per program: a program the driver has
        // not seen (a renamed exe, a new driver) compiles each pipeline in
        // full the first time a draw asks for it, a hitch of up to seconds.
        // Building them all once fills that cache (the launcher's "Build
        // shader cache" runs this with `LARP_PRELOAD=1`, which then leaves).
        // `LARP_PIPELINE_KEEP_ALL=1` keeps every listed one in memory
        // including quad variants that have never been requested by a draw.
        // One the chunk loader handed over ([`ahead`]) is made to be kept.
        let warming = !build_all()
            && !keep_all()
            && self.asked.load(Ordering::Relaxed) == u64::MAX
            && !self.resident.load(Ordering::Relaxed)
            && (!self.computes() || (*DEFER_COMPUTE && HEARTBEAT.load(Ordering::Relaxed) != 0 && waits_for_all()));
        let (mut made, passed) = super::blobs::unless_on_disk(warming, host);
        if passed {
            let released = {
                let _queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
                let asked =
                    self.asked.load(Ordering::Relaxed) != u64::MAX || self.resident.load(Ordering::Relaxed);
                if !asked {
                    self.warmed.store(true, Ordering::Relaxed);
                    self.queue_state.store(NOT_QUEUED, Ordering::Relaxed);
                }
                !asked
            };
            if released {
                let (lock, done) = &DONE;
                let _held = lock.lock().unwrap_or_else(|e| e.into_inner());
                done.notify_all();
                return;
            }
            made = host();
        }
        let compute = made.is_some() && self.computes();
        let keep = made.is_none() || compute || keep_all() || {
            let _queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
            let asked = self.asked.load(Ordering::Relaxed) != u64::MAX || self.resident.load(Ordering::Relaxed);
            if !asked {
                self.warmed.store(true, Ordering::Relaxed);
                self.queue_state.store(NOT_QUEUED, Ordering::Relaxed);
            }
            asked
        };
        if keep {
            let kept = if compute { &KEPT_COMPUTE } else { &KEPT_FOR_DRAWS };
            kept.fetch_add(u64::from(made.is_some()), Ordering::Relaxed);
            let _ = self.made.set(made);
        } else {
            RELEASED.fetch_add(1, Ordering::Relaxed);
            drop(made);
        }
        {
            let (lock, done) = &DONE;
            let _held = lock.lock().unwrap_or_else(|e| e.into_inner());
            done.notify_all();
        }
        #[cfg(feature = "diagnostics")]
        if let Some((count, first, last)) = self.dropped.lock().unwrap_or_else(|e| e.into_inner()).take() {
            tracing::debug!(
                count,
                first,
                last,
                shaders = %self.named(),
                "pipeline: made after draws or dispatches with it were dropped while it was being made"
            );
        }
    }

    /// Whether it is a compute pipeline.
    fn computes(&self) -> bool {
        matches!(self.shaders.as_slice(), [only] if only.stage == "compute")
    }

    /// Whether what a draw or dispatch with it would have written can be
    /// lost for good when it is dropped ([`wait_lasting`]): a dispatch's
    /// results are read by later passes and frames, and the title's
    /// decoration bake draws its characters' skin once, while it loads.
    fn lasting(&self) -> bool {
        self.computes()
            || self.shaders.iter().any(|s| crate::draw::BAKE_PIXEL_SHADERS.contains(&s.hash.as_str()))
    }

    /// Its shaders with the title's names for them, from their containers
    /// (diagnostics).
    #[cfg(feature = "diagnostics")]
    fn named(&self) -> String {
        let named: Vec<String> = self
            .shaders
            .iter()
            .map(|s| format!("{} {} {}", s.stage, s.hash, entry_name(&s.container).unwrap_or("?")))
            .collect();
        named.join(", ")
    }
}

/// What identifies a title pipeline across runs: its shaders, by stage and
/// container hash, and all its graphics state holds.
pub(crate) fn key_of<'a>(shaders: impl Iterator<Item = (&'a str, &'a str)>, graphics: Option<&GraphicsState>) -> String {
    let mut key = blake3::Hasher::new();
    for (stage, hash) in shaders {
        key.update(stage.as_bytes());
        key.update(hash.as_bytes());
    }
    key.update(graphics.map(|g| g.describe()).unwrap_or_default().as_bytes());
    key.finalize().to_hex()[..32].to_owned()
}

/// The title's name of a shader (`PS_<name>_<hash>_Wrapped`), as its
/// container holds it (diagnostics).
#[cfg(feature = "diagnostics")]
fn entry_name(container: &[u8]) -> Option<&str> {
    const END: &[u8] = b"_Wrapped";
    let end = container.windows(END.len()).position(|w| w == END)? + END.len();
    let start = container[..end]
        .iter()
        .rposition(|b| !(b.is_ascii_alphanumeric() || *b == b'_'))
        .map_or(0, |i| i + 1);
    std::str::from_utf8(&container[start..end]).ok()
}

/// A draw or dispatch with `p` was dropped while it was being made
/// (diagnostics): its first such drop is said at once, with the shaders'
/// names; how many there were, and in which frames, when it is made. (The
/// frame lines' counts of drops by reason cover one second in five.)
#[cfg(feature = "diagnostics")]
pub(crate) fn note_dropped(p: &Pending) {
    let frame = crate::frame::current();
    let mut dropped = p.dropped.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((count, _, last)) = dropped.as_mut() {
        *count += 1;
        *last = frame;
        return;
    }
    *dropped = Some((1, frame, frame));
    drop(dropped);
    tracing::debug!(
        frame,
        lasting = p.lasting(),
        shaders = %p.named(),
        "pipeline: a draw or dispatch dropped while it is being made (the first with this pipeline)"
    );
}

/// Why a pipeline has no host pipeline (diagnostics): its shaders that do
/// not translate, else "refused" or "being made"; `None` if it has one.
#[cfg(feature = "diagnostics")]
pub(crate) fn missing(p: &Pending) -> Option<String> {
    match p.made.get() {
        Some(Some(_)) => None,
        None => Some("being made".into()),
        Some(None) => {
            let failed: Vec<String> = p
                .shaders
                .iter()
                .filter(|s| matches!(s.translated.get(), Some(None)))
                .map(|s| format!("{} {}", s.stage, s.hash))
                .collect();
            Some(if failed.is_empty() {
                format!("refused {:?}", p.shaders)
            } else {
                failed.join(" + ")
            })
        }
    }
}

/// Graphics pipelines kept for the draws that asked for them, compute
/// pipelines (all kept), and the graphics pipelines released as soon as
/// made because nothing had asked ([`Pending::make`]).
static KEPT_FOR_DRAWS: AtomicU64 = AtomicU64::new(0);
static KEPT_COMPUTE: AtomicU64 = AtomicU64::new(0);
static RELEASED: AtomicU64 = AtomicU64::new(0);

/// Signalled whenever a worker has made a pipeline.
static DONE: (Mutex<()>, Condvar) = (Mutex::new(()), Condvar::new());

/// Waiting allowed per title frame, over all threads.
const WAIT_BUDGET: Duration = Duration::from_millis(500);

/// Pipelines queued and not made yet.
static WAITING: AtomicU64 = AtomicU64::new(0);

/// Pipelines queued and not made yet (for the frame line).
pub(crate) fn waiting() -> u64 {
    WAITING.load(Ordering::Relaxed)
}

/// The host pipeline if it is made (or is made within the frame's budget);
/// queues it on first use.
pub(crate) fn ready(p: &Arc<Pending>) -> Option<&HostPipeline> {
    let frame = crate::frame::current();
    if p.asked.load(Ordering::Relaxed) == u64::MAX
        && p.asked.compare_exchange(u64::MAX, frame, Ordering::Relaxed, Ordering::Relaxed).is_ok()
    {
        // A shader cache build with `LARP_PIPELINE_USED_ONLY` makes it ([`listed`]).
        super::created::note_used(&p.base.as_ref().map_or(&p.key, |base| &base.key).clone());
        if let Some(base) = &p.base {
            // The next start makes the variant with its pipeline ([`listed`]).
            super::created::note_quad(&base.key);
        }
        // The chunk loader's first ask in this run (Atlas Package v2.2).
        if tracking() {
            super::chunks::note(&p.key, p.made.get().is_some());
        }
    }
    if tracking() {
        used(p, frame);
    }
    if p.made.get().is_none() {
        let phases_ready = PHASES_READY.load(Ordering::Acquire);
        let late = phases_ready.then(Instant::now);
        start(p, REQUESTED);
        if !p.lasting()
            && let Some(budget) = runtime_wait_budget(phases_ready, pipeline_wait_budget(), block_all_pipelines())
        {
            bump(p);
            wait_budgeted(p, frame, budget);
        } else if waits_for_all() {
            wait_for(p, frame);
        } else {
            wait(p, frame);
            if p.made.get().is_none() && p.lasting() && p.asked.load(Ordering::Relaxed) == frame {
                wait_lasting(p, frame);
            }
        }
        if let Some(started) = late {
            let ready = p.made.get().is_some();
            tracing::info!(
                pipeline = %p.key,
                frame,
                ready,
                wait_us = started.elapsed().as_micros() as u64,
                "kestrel pipeline wait"
            );
        }
    }
    p.made.get()?.as_ref()
}

/// Default per-frame wait budget across title threads for non-lasting graphics
/// and mesh pipelines once gameplay is live (`PHASES_READY`). Fast blob-cache
/// loads (~1-5 ms) still complete on a background worker within the same frame,
/// while cold mid-game shader/mesh compiles (100 ms - 3+ s) never block the
/// title/render thread into a multi-second freeze or Windows TDR (0x887A0005).
const DEFAULT_RUNTIME_WAIT_BUDGET: Duration = Duration::from_millis(12);

fn parse_wait_budget(raw: Option<&str>) -> Option<Duration> {
    let ms = raw?.trim().parse::<u64>().ok()?;
    (ms > 0).then(|| Duration::from_millis(ms))
}

fn runtime_wait_budget(
    phases_ready: bool,
    opt_in: Option<Duration>,
    block_all: bool,
) -> Option<Duration> {
    if opt_in.is_some() {
        return opt_in;
    }
    (phases_ready && !block_all).then_some(DEFAULT_RUNTIME_WAIT_BUDGET)
}

/// `LARP_PIPELINE_BLOCK_ALL=1`: opt-in escape hatch to restore unbounded
/// synchronous compilation on the title thread during gameplay.
fn block_all_pipelines() -> bool {
    static BLOCK: OnceLock<bool> = OnceLock::new();
    *BLOCK.get_or_init(|| {
        let on = std::env::var_os("LARP_PIPELINE_BLOCK_ALL")
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("on") || v.eq_ignore_ascii_case("true"));
        if on {
            tracing::info!("pipelines: mid-game blocking compile enabled (LARP_PIPELINE_BLOCK_ALL=1)");
        }
        on
    })
}

/// Opt-in per-frame wait budget (`LARP_PIPELINE_WAIT_MS=<ms>`) for
/// non-lasting graphics pipelines. Unset uses [`DEFAULT_RUNTIME_WAIT_BUDGET`]
/// once gameplay is live (`PHASES_READY`) so mid-game compiles stay off the
/// title thread unless `LARP_PIPELINE_BLOCK_ALL=1` is set.
fn pipeline_wait_budget() -> Option<Duration> {
    static BUDGET: OnceLock<Option<Duration>> = OnceLock::new();
    *BUDGET.get_or_init(|| {
        let budget = parse_wait_budget(std::env::var("LARP_PIPELINE_WAIT_MS").ok().as_deref());
        if let Some(d) = budget {
            tracing::info!(
                budget_ms = d.as_millis() as u64,
                "pipelines: graphics pipelines use opt-in per-frame wait budget (LARP_PIPELINE_WAIT_MS)"
            );
        }
        budget
    })
}

/// Whether a draw or dispatch whose pipeline is being made waits for it,
/// however long that takes: nothing is dropped for a pipeline that is
/// being made. On where the title's watchdog can be fed
/// ([`feed_watchdog_at`]: this build of the title); otherwise the frame's
/// budget ([`wait`]) and the waits past it ([`wait_lasting`]).
///
/// Two cold runs dropped the first frames of work the title
/// sets up once and then carries from frame to frame (hair strands, the
/// sky's and the lights' caches), and stayed wrong minutes after every
/// pipeline was made (hair broken, the scene darker); a warm run,
/// same build, dropped almost nothing and was right. A warm run's late
/// pipeline is rare (18 first drops in all of it) and costs one load or
/// compile (a tenth of a second mostly; graphics ones are made on the
/// waiting thread), so it is waited for too.
fn waits_for_all() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = HEARTBEAT.load(Ordering::Relaxed) != 0;
        tracing::info!(
            on,
            "pipelines: draws and dispatches wait for every pipeline being made, however long (where the title's \
             watchdog is fed)"
        );
        on
    })
}

/// The title's watchdog heartbeat (0: not known for this build).
static HEARTBEAT: AtomicUsize = AtomicUsize::new(0);

/// The title's watchdog heartbeat is at `at` (`larp_loader::watchdog_heartbeat`).
pub(crate) fn feed_watchdog_at(at: usize) {
    HEARTBEAT.store(at, Ordering::Relaxed);
    feeder();
}

/// Whether the watchdog is fed for the whole run and not only while a title
/// thread waits for a pipeline: with GPU-based validation on
/// (`LARP_D3D12_GBV` with the debug layer; `crate::host`). Validation
/// patches every shader, a pipeline's first use then takes a third of a
/// second to a second with no title thread in [`wait_for`], and the
/// world's first frame outlasts the watchdog's 30 seconds (one run
/// was ended by the watchdog). A frame's time under validation
/// says nothing the watchdog should judge.
fn feeds_always() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var_os("LARP_D3D12_DEBUG").is_some()
            && std::env::var_os("LARP_D3D12_GBV").is_some()
    })
}

/// Title threads waiting in [`wait_for`] now.
static IN_WAIT: AtomicU64 = AtomicU64::new(0);

/// A stretch of time in which title threads waited for pipelines
/// ([`wait_for`]), from the first wait to the last one's end with less
/// than a second between waits.
struct Episode {
    began: Instant,
    frame: u64,
    /// Library loads and compiles so far when it began, and those made by
    /// title threads ([`MADE_HERE`]).
    made: u64,
    here: u64,
    waits: u64,
    longest: Duration,
    /// When the last wait ended (`None` while one is under way).
    ended: Option<Instant>,
    /// When it was last said while under way ([`tell_episode`]).
    told: Option<Instant>,
}

static EPISODE: Mutex<Option<Episode>> = Mutex::new(None);

/// Library loads and compiles so far.
fn made_so_far() -> u64 {
    super::blobs::MADE.load(Ordering::Relaxed) + super::blobs::LOADED.load(Ordering::Relaxed)
}

/// Episodes under a second, and their milliseconds (said in the
/// "host pipelines: all made" line).
static SHORT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Waits for `p` until it is made: on this thread if no worker has taken
/// it, else until the worker is done. The watchdog is fed meanwhile
/// ([`feeder`]).
///
/// A compute pipeline is made here too, not put at the front of the queue
/// for a worker: in one cold run a thread that waited hid the title's next
/// dispatch, so one pipeline was made at a time (240 compute
/// pipelines, one or two in flight, 7 of the 8 workers idle). With every
/// pipeline queued at creation ([`created`]) the workers are all busy, and
/// a pipeline put at the front waited for one of them to come free; made
/// here, the title's next need is a compiler of its own beside the
/// workers. (The budgeted waits leave compute to the workers: a compile
/// can take many seconds, and those waits can end.)
fn wait_for(p: &Arc<Pending>, frame: u64) {
    let _zone = larp_tracy::zone!("pipeline: wait until made");
    feeder();
    if IN_WAIT.fetch_add(1, Ordering::Relaxed) == 0 {
        let mut episode = EPISODE.lock().unwrap_or_else(|e| e.into_inner());
        match episode.as_mut() {
            Some(e) => e.ended = None,
            None => {
                *episode = Some(Episode {
                    began: Instant::now(),
                    frame,
                    made: made_so_far(),
                    here: MADE_HERE.load(Ordering::Relaxed),
                    waits: 0,
                    longest: Duration::ZERO,
                    ended: None,
                    told: None,
                })
            }
        }
    }
    let started = Instant::now();
    if claim(p) {
        let _noted = crate::stall::doing(crate::stall::Doing::PipelineMake, frame);
        make_here(p);
        // A slow one in play is a hitch: which kind, so the next start can
        // have it (a new creation of the title's is listed for the next
        // start, a quad mask variant is noted for it).
        let took = started.elapsed();
        if took >= Duration::from_millis(50) {
            tracing::info!(
                ms = took.as_millis() as u64,
                key = %p.key,
                quad_mask_variant = p.base.is_some(),
                compute = p.computes(),
                shaders = ?p.shaders,
                "pipeline: made in play on a title thread (a hitch); the next start makes it with the others"
            );
        }
    } else {
        let _noted = crate::stall::doing(crate::stall::Doing::PipelineWait, frame);
        let (lock, done) = &DONE;
        let mut held = lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut said = Duration::from_secs(60);
        while p.made.get().is_none() {
            held = done.wait_timeout(held, Duration::from_secs(1)).unwrap_or_else(|e| e.into_inner()).0;
            if started.elapsed() >= said {
                said *= 2;
                tracing::warn!(
                    s = started.elapsed().as_secs(),
                    being_made = waiting(),
                    shaders = ?p.shaders,
                    "pipeline: a draw or dispatch is still waiting for it"
                );
            }
        }
    }
    let waited = started.elapsed();
    let mut episode = EPISODE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(e) = episode.as_mut() {
        e.waits += 1;
        e.longest = e.longest.max(waited);
        if IN_WAIT.fetch_sub(1, Ordering::Relaxed) == 1 {
            e.ended = Some(Instant::now());
        }
    } else {
        IN_WAIT.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Ends the episode if no wait is under way and the last ended a second
/// ago or more: said in a line if it took a second or more.
fn end_episode() {
    let mut episode = EPISODE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(e) = episode.as_ref() else { return };
    let Some(ended) = e.ended else { return };
    if IN_WAIT.load(Ordering::Relaxed) != 0 || ended.elapsed() < Duration::from_secs(1) {
        return;
    }
    let took = ended.duration_since(e.began);
    if took >= Duration::from_secs(1) {
        tracing::debug!(
            frames_begun_meanwhile = crate::frame::current().saturating_sub(e.frame),
            first_frame = e.frame,
            s = format_args!("{:.1}", took.as_secs_f64()),
            pipelines_made_meanwhile = made_so_far().saturating_sub(e.made),
            made_by_title_threads = MADE_HERE.load(Ordering::Relaxed).saturating_sub(e.here),
            waits = e.waits,
            longest_s = format_args!("{:.1}", e.longest.as_secs_f64()),
            still_being_made = waiting(),
            "pipelines: title threads waited for pipelines being made"
        );
    } else {
        SHORT[0].fetch_add(1, Ordering::Relaxed);
        SHORT[1].fetch_add(took.as_millis() as u64, Ordering::Relaxed);
    }
    *episode = None;
}

/// Says an episode under way every 30 s (its end is said by
/// [`end_episode`]; in one run it never ended, and no single wait reached
/// the minute that [`wait_for`] warns at): how long so far, the pipelines
/// made meanwhile (by anyone: loaded or compiled), and who is making what.
fn tell_episode() {
    const EVERY: Duration = Duration::from_secs(30);
    let mut episode = EPISODE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(e) = episode.as_mut() else { return };
    if e.told.unwrap_or(e.began).elapsed() < EVERY {
        return;
    }
    e.told = Some(Instant::now());
    let workers = WORKERS.load(Ordering::Relaxed);
    let busy = BUSY.load(Ordering::Relaxed);
    tracing::debug!(
        s = e.began.elapsed().as_secs(),
        first_frame = e.frame,
        frames_begun_meanwhile = crate::frame::current().saturating_sub(e.frame),
        pipelines_made_meanwhile = made_so_far().saturating_sub(e.made),
        made_by_title_threads = MADE_HERE.load(Ordering::Relaxed).saturating_sub(e.here),
        waits_ended = e.waits,
        title_threads_waiting = IN_WAIT.load(Ordering::Relaxed),
        title_threads_making = HERE_NOW.load(Ordering::Relaxed),
        workers_making = busy,
        workers_idle = workers.saturating_sub(busy),
        being_made = waiting(),
        "pipelines: title threads are waiting for pipelines being made (every 30 s while it lasts)"
    );
}

/// Starts, once, the thread that feeds the title's watchdog twice a second
/// while pipelines are queued or being made ([`WAITING`]) or a title thread
/// waits for one, or all the time ([`feeds_always`]) (its heartbeat changes,
/// as when the title advances: the watchdog ends the title after 30 seconds
/// without a change), and ends the wait episodes ([`end_episode`]).
///
/// While the queue is not empty, and not only while a title thread waits
/// in here: at its start the title maps its memory pool for some hundred
/// frames' worth of time without ending a frame, in no call of ours, and
/// that stretch grows with what the workers compile beside it (2.3 s with
/// every pipeline loaded from its blob in one run; with the blobs refused
/// and compiled anew, 88 s in another, and three more were ended by
/// the watchdog 30 s into it with no wait of ours under way).
fn feeder() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let spawned = std::thread::Builder::new().name("larp-watchdog-feed".into()).spawn(|| {
            let mut fed = false;
            loop {
                std::thread::sleep(Duration::from_millis(500));
                let at = HEARTBEAT.load(Ordering::Relaxed);
                if at != 0
                    && (WAITING.load(Ordering::Relaxed) != 0
                        || IN_WAIT.load(Ordering::Relaxed) != 0
                        || AT_PHASES.load(Ordering::Relaxed)
                        || feeds_always())
                {
                    // SAFETY: the heartbeat of this build of the title
                    // (`larp_loader::watchdog_heartbeat`), an aligned
                    // 8-byte value in its mapped data; the title only
                    // stores times there and compares them.
                    unsafe { (*(at as *const AtomicU64)).fetch_add(1, Ordering::Relaxed) };
                    FEEDS.fetch_add(1, Ordering::Relaxed);
                    if !fed {
                        fed = true;
                        if feeds_always() {
                            tracing::info!("title's watchdog: fed for the whole run (GPU-based validation is on)");
                        } else {
                            tracing::info!("title's watchdog: fed while pipelines are being made");
                        }
                    }
                }
                end_episode();
                tell_episode();
            }
        });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "title's watchdog: no thread to feed it");
        }
    });
}

/// Times the watchdog was fed ([`feeder`]).
static FEEDS: AtomicU64 = AtomicU64::new(0);

/// The waits past the frame's budget ([`wait_lasting`]) go only to work
/// the title asks for once (as first made they did not):
///
/// - Only in the frame a pipeline is first asked for. A program the title
///   runs every frame asks again in the next one and loses one frame's
///   output; one it runs once has no next frame. At world entry in one cold run
///   753 pipelines' lasting work and 562 others
///   were dropped in one frame; "made after drops" showed most of them
///   running every frame (CS_ComputeImposterTransform: 16,294 dispatches
///   dropped over 54 frames), and 15 of the 17 waits were lost, at
///   4 s a frame, until the 60 s the run had were gone.
/// - The pipeline waited for goes to the front of the queue: it waited
///   behind the 1,145 asked for before it, which a 4 s wait cannot outlast.
/// - In place of 60 s per run: waits bank a quarter of the time that
///   passes, up to this, so later once-work (a character baked as it
///   streams in) still finds some, and frames are held for no more than a
///   quarter of any long stretch.
const LASTING_BANK: Duration = Duration::from_secs(8);

/// Puts `p`, asked for and not taken by a worker yet, at the front of the queue.
fn bump(p: &Arc<Pending>) {
    let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    if p.queue_state.load(Ordering::Relaxed) == REQUESTED {
        // The entry further back is passed over once a worker has taken it.
        queue.requested.push_front(p.clone());
    }
}

/// A draw or dispatch keeps what it would write when its pipeline is still
/// being made:
///
/// - A graphics pipeline no worker has taken yet is made by the title's
///   thread that waits for it, within the frame's wait ([`wait`]), not
///   behind the queued ones. In one run the workers were
///   at the compute programs a change had made new (1,757 queued), and the
///   decoration bake's first draw (`PS_BakeDecorations`) waited
///   its 500 ms for one of them to come free and was dropped: its pipeline
///   was made 0.8 s after its first bind, the driver's part in 11 ms.
///   Graphics pipelines took a driver at most 2.1 s in those runs
///   (90% under 0.45 s); compute pipelines up to 14 s (90% under 2.6 s),
///   and are left to the workers.
/// - A draw or dispatch whose loss lasts ([`Pending::lasting`]) waits on
///   past the frame's wait ([`wait_lasting`]).
///
/// Takes `p` from the queue for the calling thread to make, if it is queued
/// and no worker has taken it ([`Queue::pop`] passes it over then); whether
/// it did.
fn claim(p: &Pending) -> bool {
    let _queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    let state = p.queue_state.load(Ordering::Relaxed);
    if !matches!(state, QUEUED | FAR | NEAR | REQUESTED) {
        return false;
    }
    p.queue_state.store(MAKING, Ordering::Relaxed);
    true
}

/// Makes `p` on this thread ([`claim`]ed): counted as a worker counts it,
/// and the last one made says the queue ran out as a worker would (in one run
/// title threads made the last ones of world entry, and the "all
/// made" line after it never came).
fn make_here(p: &Pending) {
    HERE_NOW.fetch_add(1, Ordering::Relaxed);
    timed_make(p, true);
    HERE_NOW.fetch_sub(1, Ordering::Relaxed);
    MADE_HERE.fetch_add(1, Ordering::Relaxed);
    finished(p);
}

/// Makes `p` for a draw or dispatch that asked for it (`here`: on the
/// asking title thread): with the chunks or their lists on, a making of
/// 100 ms or more goes to `chunk-slow.tsv` (`super::chunks::slow`).
fn timed_make(p: &Pending, here: bool) {
    if !tracking() {
        p.make();
        return;
    }
    let began = Instant::now();
    p.make();
    let took = began.elapsed();
    let how = super::blobs::last_how();
    if took >= Duration::from_millis(100) {
        let names: Vec<String> = p.shaders.iter().map(|s| format!("{} {}", s.stage, s.hash)).collect();
        super::chunks::slow(took.as_secs_f64() * 1e3, how, here, &p.key, &names.join(" + "));
    }
}

/// Pipelines made by the title's threads that waited for them ([`claim`]).
static MADE_HERE: AtomicU64 = AtomicU64::new(0);
/// Title threads making a pipeline now ([`make_here`]), workers making one
/// now, and workers started ([`workers`]).
static HERE_NOW: AtomicU64 = AtomicU64::new(0);
static BUSY: AtomicU64 = AtomicU64::new(0);
static WORKERS: AtomicU64 = AtomicU64::new(0);

/// Pipelines being made now, by workers and by title threads.
pub(crate) fn making_now() -> u64 {
    BUSY.load(Ordering::Relaxed) + HERE_NOW.load(Ordering::Relaxed)
}

/// What all of a frame's waits past its budget may take ([`wait_lasting`]).
const LASTING_FRAME: Duration = Duration::from_secs(4);

/// Waits on for `p` after the frame's budget ([`wait`]) when what its draw
/// or dispatch writes would be lost for good: up to [`LASTING_FRAME`] for
/// all of a frame's such waits together, and what is banked
/// ([`LASTING_BANK`]), so no frame is held anywhere near the title's watchdog (about 30 s
/// without its main thread advancing, `larp-loader` `hooks`). A compute
/// pipeline is waited for, not made here: one can take a driver many
/// seconds, and a wait can end.
fn wait_lasting(p: &Arc<Pending>, frame: u64) {
    let _zone = larp_tracy::zone!("pipeline: wait past the frame's budget");
    /// The frame `frame_spent` is of; what was taken of it; what is
    /// banked ([`LASTING_BANK`]) and when that was last counted.
    struct Spent {
        frame: u64,
        frame_spent: Duration,
        bank: Option<(Duration, Instant)>,
    }
    static SPENT: Mutex<Spent> = Mutex::new(Spent {
        frame: u64::MAX,
        frame_spent: Duration::ZERO,
        bank: None,
    });
    let left = {
        let mut spent = SPENT.lock().unwrap_or_else(|e| e.into_inner());
        if spent.frame != frame {
            (spent.frame, spent.frame_spent) = (frame, Duration::ZERO);
        }
        let now = Instant::now();
        let (banked, at) = spent.bank.unwrap_or((LASTING_BANK, now));
        let room = (banked + now.duration_since(at) / 4).min(LASTING_BANK);
        spent.bank = Some((room, now));
        let left = LASTING_FRAME.saturating_sub(spent.frame_spent).min(room);
        spent.frame_spent += left;
        if let Some((banked, _)) = spent.bank.as_mut() {
            *banked = banked.saturating_sub(left);
        }
        left
    };
    if left.is_zero() {
        return;
    }
    let started = Instant::now();
    if !p.computes() && claim(p) {
        make_here(p);
    } else {
        bump(p);
        until_made(p, left);
    }
    let waited = started.elapsed().min(left);
    {
        let mut spent = SPENT.lock().unwrap_or_else(|e| e.into_inner());
        if spent.frame == frame {
            spent.frame_spent = spent.frame_spent.saturating_sub(left - waited);
        }
        if let Some((banked, _)) = spent.bank.as_mut() {
            *banked = (*banked + (left - waited)).min(LASTING_BANK);
        }
    }
    let kept = p.made.get().is_some();
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        tracing::debug!(
            frame,
            ms = waited.as_millis() as u64,
            kept,
            "pipeline: a draw or dispatch whose loss would last waited for it past the frame's budget (the first)"
        );
    });
    KEPT[usize::from(!kept)].fetch_add(1, Ordering::Relaxed);
    KEPT_MS.fetch_add(waited.as_millis() as u64, Ordering::Relaxed);
}

/// Waits past the frames' budgets ([`wait_lasting`]) that ended with the
/// pipeline made, and those that did not; and their milliseconds.
static KEPT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static KEPT_MS: AtomicU64 = AtomicU64::new(0);

/// Waits until `p` is made or `left` has passed.
fn until_made(p: &Pending, left: Duration) {
    let started = Instant::now();
    let (lock, done) = &DONE;
    let mut held = lock.lock().unwrap_or_else(|e| e.into_inner());
    while p.made.get().is_none() {
        let rest = left.saturating_sub(started.elapsed());
        if rest.is_zero() {
            break;
        }
        held = done.wait_timeout(held, rest).unwrap_or_else(|e| e.into_inner()).0;
    }
}

/// The key of the quad mask variant of the pipeline with `key`.
fn quad_key(key: &str) -> String {
    blake3::hash(format!("{key} quad mask").as_bytes()).to_hex()[..32].to_owned()
}

/// Title pipelines by key: the title's creation of one the list named
/// gets the one queued or made already, and so does a second creation of
/// the same.
static SHARED: Mutex<Option<HashMap<String, Arc<Pending>>>> = Mutex::new(None);

/// The one pipeline with `p`'s key.
pub(crate) fn shared(p: Pending) -> Arc<Pending> {
    let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    shared.get_or_insert_with(HashMap::new).entry(p.key.clone()).or_insert_with(|| Arc::new(p)).clone()
}

/// Hands `p` to the workers unless it is queued or made, or one of its
/// shaders is skipped (`LARP_SKIP_PIPELINES`).
fn queue(p: &Arc<Pending>) {
    // One made and released already has its blob: its first draw makes it.
    if p.warmed.load(Ordering::Relaxed) {
        return;
    }
    if unused_left_out(p) {
        return;
    }
    if super::skipped_shader(&p.shaders).is_none() && !p.shaders.is_empty() {
        start(p, QUEUED);
    }
}

/// `LARP_PIPELINE_USED_ONLY=1` (the launcher's shader cache build in its
/// "used first" mode): the keys of the pipelines play has asked for
/// (`super::created::used`). Only those graphics pipelines are queued, and
/// every compute pipeline; the rest wait for a draw. On AMD the driver's
/// cache of a program takes no more once full (one file stopped at 1,920 MiB
/// with 31,000 of the 88,000 listed outside it, each compiled again at its
/// first draw in every run): built alone, the used ones fit, with room for
/// those play meets later.
static USED_ONLY: std::sync::LazyLock<Option<std::collections::HashSet<String>>> = std::sync::LazyLock::new(|| {
    let on = std::env::var("LARP_PIPELINE_USED_ONLY").is_ok_and(|v| matches!(v.trim(), "1" | "on"));
    on.then(|| {
        let used = super::created::used();
        tracing::info!(used = used.len(), "pipelines: only those play asked for are made (LARP_PIPELINE_USED_ONLY)");
        used
    })
});

/// Whether `p` is a graphics pipeline play never asked for, left out under
/// [`USED_ONLY`].
fn unused_left_out(p: &Pending) -> bool {
    !keep_all() && USED_ONLY.as_ref().is_some_and(|used| {
        let key = p.base.as_ref().map_or(&p.key, |base| &base.key);
        // With the chunk loader on, its general set and the Atlas's keys are
        // built too (`super::chunks::preload_wants`; Atlas Package v2.2).
        p.graphics.is_some() && !used.contains(key) && !super::chunks::preload_wants(key)
    })
}

/// At the title's creation of a pipeline: the one with its key, queued for
/// the workers. The first creation starts the listed ones ([`listed`]).
static STARTUP_VARIANTS: Mutex<Option<std::collections::HashSet<String>>> = Mutex::new(None);
static ARCHIVE_VARIANTS: Mutex<Vec<super::created::Listed>> = Mutex::new(Vec::new());

fn queue_variant(base: &Arc<Pending>, recipe: super::created::Listed) {
    // Both the warm list and the game can submit the same variant. Keep one
    // target for each key, including inferred mesh targets outside the manifest.
    let key = recipe.key();
    if !STARTUP_VARIANTS.lock().unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(Default::default).insert(key) {
        return;
    }
    if !base.shaders.iter().map(|s| (s.stage, &s.hash)).eq(recipe.shaders.iter().map(|(s,h)| (*s,h))) {
        // The archive scan may still be in progress. Resolve at the phase barrier.
        let mut variants = ARCHIVE_VARIANTS.lock().unwrap_or_else(|e| e.into_inner());
        variants.push(recipe);
        return;
    }
    queue_pair(base.shaders.clone(), &recipe);
}

fn queue_archive_variant(recipe: &super::created::Listed) {
    let programs: Option<Vec<_>> = {
        let table = super::SHADERS.lock().unwrap_or_else(|e| e.into_inner());
        let Some(table) = table.as_ref() else { return };
        recipe.shaders.iter().map(|(stage, hash)| {
            table.values().find(|s| s.stage == *stage && s.hash == *hash).cloned()
        }).collect()
    };
    if let Some(programs) = programs {
        queue_pair(programs, recipe);
    } else {
        tracing::warn!(key = recipe.key(), "preload: shader pair unavailable in title archive");
    }
}

fn queue_pair(shaders: Vec<Arc<Shader>>, recipe: &super::created::Listed) {
    let extra = shared(Pending::new(shaders, recipe.graphics()));
    queue(&extra);
    queue(&shared(Pending::quad_of(&extra)));
}

pub(crate) fn created(p: Pending, record: &super::created::Record) -> Arc<Pending> {
    static LISTED: std::sync::Once = std::sync::Once::new();
    LISTED.call_once(listed);
    CREATED[usize::from(p.computes())].fetch_add(1, Ordering::Relaxed);
    let p = shared(p);
    queue(&p);
    // On a fresh cache the game supplies the second batch only during world
    // loading. Include its variants in the same render-phase wait as the bases.
    if p.graphics.is_some() && preload_variants(keep_all(), build_all(), USED_ONLY.is_some())
        && !PHASES_READY.load(Ordering::Acquire)
    {
        queue(&shared(Pending::quad_of(&p)));
        for extra in super::created::variants::from_record(p.key(), record) {
            queue_variant(&p, extra);
        }
    }
    p
}

fn preload_variants(keep: bool, build: bool, used_only: bool) -> bool {
    keep || (build && !used_only)
}

/// Queues every pipeline the list of earlier runs names
/// (`super::created`), on a thread of its own, and starts the progress
/// ([`progress`]). The title creates its first pipelines in its first
/// seconds, before its menu; from then the workers have the whole set, the
/// second batch included, which the title itself creates only when its
/// world loads.
///
/// Compile all includes every graphics variant. Selective modes use the
/// previously requested variants to keep the startup workload smaller.
fn listed() {
    super::commit::refresh();
    HOLD.store(true, Ordering::Relaxed);
    let spawned = std::thread::Builder::new().name("larp-pipelines-listed".into()).spawn(|| {
        let began = Instant::now();
        // Read here, off the title's threads: the first draw's note finds it read.
        let _ = super::created::used();
        let list = super::created::list();
        let bytes = super::created::container_bytes();
        let mut stored = super::created::ListedShaders::new(&bytes);
        let with_variant = super::created::quads();
        // Compile-all (and the full shader cache build) makes the quad mask
        // variant of every graphics pipeline too, not only those a draw
        // asked for before: the first draw with a new one compiled it on a
        // title thread (one run: two stalls of 0.8 s, both such variants).
        // Queued after every pipeline itself, so those are made first.
        let every_variant = preload_variants(keep_all(), build_all(), USED_ONLY.is_some());
        let mut spare_of: Vec<Arc<Pending>> = Vec::new();
        let [mut queued, mut variants, mut without_shader] = [0u64; 3];
        for listed in &list {
            let shaders: Option<Vec<Arc<Shader>>> = listed
                .shaders
                .iter()
                .map(|(stage, hash)| stored.resolve(stage, hash))
                .collect();
            let Some(shaders) = shaders else {
                without_shader += 1;
                continue;
            };
            let p = shared(Pending::new(shaders, listed.graphics()));
            queue(&p);
            queued += 1;
            if p.graphics.is_some() {
                if every_variant {
                    for extra in super::created::variants::from_list(p.key(), listed) {
                        queue_variant(&p, extra);
                    }
                }
                if with_variant.contains(p.key()) {
                    queue(&shared(Pending::quad_of(&p)));
                    variants += 1;
                } else if every_variant {
                    spare_of.push(p);
                }
            }
        }
        let spares = spare_of.len() as u64;
        for base in spare_of {
            queue(&shared(Pending::quad_of(&base)));
        }
        if every_variant && let Some(load) = super::ARCHIVE_PRELOAD.get() {
            load();
        }
        tracing::info!(
            listed = list.len(),
            queued,
            quad_mask_variants = variants,
            quad_mask_variants_never_drawn = spares,
            without_a_stored_shader = without_shader,
            ms = began.elapsed().as_millis() as u64,
            "pipelines: those of the title's creations in earlier runs are queued"
        );
        LISTED_QUEUED.store(true, Ordering::Release);
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "pipelines: no thread to queue the listed ones");
        LISTED_QUEUED.store(true, Ordering::Release);
    }
    progress();
}

/// Whether [`listed`] has queued all it had.
static LISTED_QUEUED: AtomicBool = AtomicBool::new(false);

/// Whether the title is kept at its menu ([`holding_input`]).
static HOLD: AtomicBool = AtomicBool::new(false);

/// Whether the title gets no input yet: from its first creation of a
/// pipeline until the workers' queue has been empty for [`HOLD_EMPTY`]
/// with the listed pipelines queued. The title's menu shows and its world
/// does not start; the menu's own first batch is created within 4 s of
/// the first creation (58,003 graphics pipelines), far
/// faster than the workers make it, so a queue that long empty has no
/// more coming before a button is pressed. Held once: the pipelines the title creates
/// later (the second batch of a first run, with no list; tens in play)
/// are made beside the title.
pub fn holding_input() -> bool {
    HOLD.load(Ordering::Relaxed)
}

const HOLD_EMPTY: Duration = Duration::from_secs(3);

/// Whether the title stands in [`wait_until_all_made`] (its watchdog is
/// fed meanwhile, [`feeder`]).
static AT_PHASES: AtomicBool = AtomicBool::new(false);
static PHASES_READY: AtomicBool = AtomicBool::new(false);
static STARTUP_OOM: AtomicBool = AtomicBool::new(false);

pub(super) fn check_allocation_error(code: i32) {
    if code == 0x8007000eu32 as i32 && !PHASES_READY.load(Ordering::Acquire)
        && !STARTUP_OOM.swap(true, Ordering::AcqRel)
    {
        tracing::error!("pipeline allocation failed (E_OUTOFMEMORY), stopping before gameplay");
    }
}

fn stop_if_exhausted() {
    if STARTUP_OOM.load(Ordering::Acquire) {
        tracing::error!("startup cancelled: Direct3D could not allocate all pipelines");
        std::process::exit(32);
    }
}

static BUILDING_PHASES: AtomicBool = AtomicBool::new(false);

/// Enter pressure control before constructors enqueue their first PSO.
/// The watchdog's AT_PHASES flag is only for the subsequent wait.
pub fn begin_render_phases() {
    BUILDING_PHASES.store(true, Ordering::Release);
    refresh_commit();
}

/// Returns when no pipeline is queued or being made: called on the
/// title's thread where the title itself waits for all its pipeline jobs,
/// at the end of the routine that builds its render phases
/// (`frame_render_phases_create`).
/// That routine's constructors create the
/// title's second batch, some 23,500 pipelines, after the start is
/// pressed, and then wait with no limit for the console's compiles; here
/// a creation returns at once, so that wait is over at once and the world
/// started 23 s later with the batch still being made. In a run whose
/// list named the batch ([`listed`]) the queue is empty by then, and this
/// returns at once; in a first run the title stands on its loading screen
/// until the batch is made, the count at the top ([`progress`]).
pub fn wait_until_all_made() {
    let began = Instant::now();
    let waiting = WAITING.load(Ordering::Relaxed);
    feeder();
    AT_PHASES.store(true, Ordering::Relaxed);
    refresh_commit();
    while (keep_all() && holding_input() && !LISTED_QUEUED.load(Ordering::Acquire))
        || WAITING.load(Ordering::Acquire) > 0
    {
        std::thread::sleep(Duration::from_millis(50));
    }
    if keep_all() {
        let variants = std::mem::take(&mut *ARCHIVE_VARIANTS.lock().unwrap_or_else(|e| e.into_inner()));
        for recipe in &variants {
            queue_archive_variant(recipe);
        }
        while WAITING.load(Ordering::Acquire) > 0 {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    // Count successful resident PSOs only, never queued or excluded ones.
    let mut targets = STARTUP_VARIANTS.lock().unwrap_or_else(|e| e.into_inner())
        .take().unwrap_or_default();
    if keep_all() {
        targets.extend(super::created::variants::targets().map(str::to_owned));
    }
    let variants = {
        let map = SHARED.lock().unwrap_or_else(|e| e.into_inner());
        let resident = |k: &str| map.as_ref().and_then(|m| m.get(k))
            .is_some_and(|p| matches!(p.made.get(), Some(Some(_))));
        targets.iter().filter(|k| resident(k) && resident(&quad_key(k))).count() as u32
    };
    if keep_all() {
        let missing = targets.len().saturating_sub(variants as usize);
        tracing::info!(expected = targets.len(), resident_pairs = variants, missing, "startup pipeline variants");
        if missing != 0 {
            tracing::warn!(missing, "startup incomplete: some variant pairs unavailable");
        }
    }
    stop_if_exhausted();
    super::audit::begin(keep_all(), variants);
    PHASES_READY.store(true, Ordering::Release);
    BUILDING_PHASES.store(false, Ordering::Release);
    AT_PHASES.store(false, Ordering::Relaxed);
    tracing::info!(
        kept_graphics = KEPT_FOR_DRAWS.load(Ordering::Relaxed),
        kept_compute = KEPT_COMPUTE.load(Ordering::Relaxed),
        released = RELEASED.load(Ordering::Relaxed),
        queued_at_its_start = waiting,
        ms = began.elapsed().as_millis() as u64,
        "pipelines: the title's render phases are built, it was held until every queued pipeline was made"
    );
}

/// Pipelines made of those ever queued (by workers and by title threads).
static FINISHED: Mutex<u64> = Mutex::new(0);

fn startup() -> bool {
    holding_input() || BUILDING_PHASES.load(Ordering::Acquire) || AT_PHASES.load(Ordering::Relaxed)
}

thread_local! {
    static BACKGROUND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn may_wait_for_writer() -> bool {
    startup() && BACKGROUND.get()
}

fn complete(finished: &Mutex<u64>, waiting: &AtomicU64) -> bool {
    let mut made = finished.lock().unwrap_or_else(|e| e.into_inner());
    *made += 1;
    waiting.fetch_sub(1, Ordering::Release) == 1
}

fn counts() -> (u64, u64) {
    let made = FINISHED.lock().unwrap_or_else(|e| e.into_inner());
    (*made, WAITING.load(Ordering::Relaxed))
}

/// One left the queue made: counted out of [`WAITING`] if it was counted
/// in (one the chunk loader made ahead was not, [`ahead`]).
fn finished(p: &Pending) {
    if p.counted.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1)).is_err() {
        return;
    }
    let last = complete(&FINISHED, &WAITING);
    if startup() && super::commit::completed() {
        refresh_commit();
    }
    if last {
        say_drained();
    }
}

/// Starts the thread that shows the queue's progress across the top of
/// the picture while pipelines are being made, a bar and "made / of" for
/// the batch since the queue was last empty (while the title is held, and
/// later for a batch of [`SHOWN_FROM`] or more), and that ends the hold.
fn progress() {
    /// A batch smaller than this after the hold is not shown: a handful
    /// made in play would flash the bar.
    const SHOWN_FROM: u64 = 10;
    let spawned = std::thread::Builder::new().name("larp-pipelines-progress".into()).spawn(|| {
        // What was finished when the batch began, and since when the queue is empty.
        let mut batch_from = 0;
        let mut batch_made_from = super::blobs::MADE.load(Ordering::Relaxed);
        let mut batch_loaded_from = super::blobs::LOADED.load(Ordering::Relaxed);
        let mut empty_since: Option<Instant> = None;
        let mut shown: Option<(u64, u64, String)> = None;
        loop {
            std::thread::sleep(Duration::from_millis(250));
            let (completed, waiting) = counts();
            let made = completed.saturating_sub(batch_from);
            let of = made + waiting;
            let compiled = super::blobs::MADE.load(Ordering::Relaxed).saturating_sub(batch_made_from);
            let loaded = super::blobs::LOADED.load(Ordering::Relaxed).saturating_sub(batch_loaded_from);
            let loading_cache = loaded > 0 && loaded >= compiled;
            let hold = HOLD.load(Ordering::Relaxed);
            if startup() && waiting != 0 {
                refresh_commit();
            }
            if waiting == 0 {
                let since = *empty_since.get_or_insert_with(Instant::now);
                if hold && LISTED_QUEUED.load(Ordering::Acquire) && since.elapsed() >= HOLD_EMPTY
                    && WAITING.load(Ordering::Acquire) == 0
                {
                    HOLD.store(false, Ordering::Relaxed);
                    tracing::info!(
                        made,
                        loaded_with_blob = super::blobs::LOADED.load(Ordering::Relaxed),
                        skipped_with_blob = super::blobs::PASSED_OVER.load(Ordering::Relaxed),
                        created_without_blob = super::blobs::MADE.load(Ordering::Relaxed),
                        "pipelines: every queued one is made, the title gets its input"
                    );
                    if std::env::var_os("LARP_PRELOAD").is_some_and(|v| v != "0") {
                        preload_done(made);
                    }
                }
                if !HOLD.load(Ordering::Relaxed) {
                    batch_from = completed;
                    batch_made_from = super::blobs::MADE.load(Ordering::Relaxed);
                    batch_loaded_from = super::blobs::LOADED.load(Ordering::Relaxed);
                    if shown.take().is_some() {
                        crate::overlay::hide_top();
                    }
                    continue;
                }
            } else {
                empty_since = None;
            }
            if !hold && of < SHOWN_FROM { continue; }
            let display = if hold && waiting == 0 {
                let (file, done, total) = *super::ARCHIVE_PROGRESS.lock().unwrap();
                if LISTED_QUEUED.load(Ordering::Acquire) {
                    (0, 0, "Finishing preload".to_owned())
                } else if file == 0 {
                    (0, 0, "Listing pipelines".to_owned())
                } else if total == 0 {
                    (0, 0, format!("Scanning shader file {file}"))
                } else {
                    (done as u64, total as u64, format!("Shaders (file {file})"))
                }
            } else {
                let key = if loading_cache { "overlay.loading_pipelines" } else { "overlay.compiling_pipelines" };
                (made, of, larp_core::i18n::text(key).to_string())
            };
            if shown.as_ref() != Some(&display) {
                let (done, total, title) = &display;
                let count = if *total == 0 { String::new() } else { format!("{done} / {total}") };
                if hold { tracing::info!("kestrel preload: {title} {count}"); }
                crate::overlay::show_at_top(progress_panel(*done, *total, title, count));
                shown = Some(display);
            }
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "pipelines: no thread for their progress, the title is not held at its menu");
        HOLD.store(false, Ordering::Relaxed);
    }
}

/// The progress panel: the count, and a bar under it.
fn progress_panel(made: u64, of: u64, title: &str, count: String) -> crate::overlay::Panel {
    use crate::overlay::{Band, Panel, Row, Span, Tone};
    const COLUMNS: u16 = 40;
    let count_w = larp_core::i18n::display_width(&count) as u16;
    let filled = if of == 0 { 0 } else { (made * u64::from(u16::MAX) / of) as u16 };
    Panel {
        columns: COLUMNS,
        rows: vec![
            Row {
                band: Band::Plain,
                spans: vec![
                    Span { column: 0, text: title.into(), tone: Tone::Text },
                    Span { column: COLUMNS.saturating_sub(count_w), text: count, tone: Tone::Value },
                ],
            },
            Row { band: Band::Meter { parts: vec![(filled, [120, 170, 255])], mark: None, thick: 4 }, spans: Vec::new() },
        ],
    }
}

/// Title pipelines created (with shaders): graphics and mesh, compute.
static CREATED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Waits for `p` while frame `frame` has budget left ([`WAIT_BUDGET`]).
///
/// The frame's budget is one for all threads together: a thread that
/// waits takes what is left of it and gives back what it did not use.
/// Counted only when a wait had ended, the budget was one per thread: each
/// of the title's five recording threads began its first wait of a frame
/// with nothing counted yet and waited the whole half second, 2.5 s of
/// waiting in every frame in which pipelines were being made (several runs:
/// "2504 ms waiting for pipelines" in each such frame).
fn run_with_frame_budget(
    spent_lock: &Mutex<(u64, Duration)>,
    budget: Duration,
    frame: u64,
    f: impl FnOnce(Duration),
) {
    let left = {
        let mut spent = spent_lock.lock().unwrap_or_else(|e| e.into_inner());
        if spent.0 != frame {
            *spent = (frame, Duration::ZERO);
        }
        let left = budget.saturating_sub(spent.1);
        spent.1 += left;
        left
    };
    if left.is_zero() {
        return;
    }
    let started = Instant::now();
    f(left);
    let waited = started.elapsed().min(left);
    {
        let mut spent = spent_lock.lock().unwrap_or_else(|e| e.into_inner());
        // A frame that began meanwhile has its own budget.
        if spent.0 == frame {
            spent.1 = spent.1.saturating_sub(left - waited);
        }
    }
    #[cfg(feature = "diagnostics")]
    crate::copystat::add(
        crate::copystat::C::PipelineWaitUs,
        started.elapsed().as_micros() as u64,
    );
}

fn wait(p: &Pending, frame: u64) {
    let _zone = larp_tracy::zone!("pipeline: wait in the frame's budget");
    // The frame the budget belongs to, and what was waited of it (or is
    // taken by a thread waiting now).
    static SPENT: Mutex<(u64, Duration)> = Mutex::new((u64::MAX, Duration::ZERO));
    run_with_frame_budget(&SPENT, WAIT_BUDGET, frame, |left| {
        // (A graphics pipeline takes a driver well under the budget mostly;
        // one made here can take longer, and the frame's budget is spent then.)
        if !p.computes() && claim(p) {
            make_here(p);
        } else {
            until_made(p, left);
        }
    });
}

/// Waits up to `budget` per title frame (shared across all threads) for a
/// worker to finish `p`, never calling `make_here()` on the title thread.
fn wait_budgeted(p: &Pending, frame: u64, budget: Duration) {
    let _zone = larp_tracy::zone!("pipeline: budgeted worker wait");
    static SPENT: Mutex<(u64, Duration)> = Mutex::new((u64::MAX, Duration::ZERO));
    run_with_frame_budget(&SPENT, budget, frame, |left| {
        until_made(p, left);
    });
}

/// Where a pipeline stands with the makers.
const NOT_QUEUED: u8 = 0;
/// Listed, or created by the title, and asked for by nothing yet.
const QUEUED: u8 = 1;
/// Handed over by the chunk loader ([`ahead`], `LARP_CHUNKS=1`; Atlas
/// Package v2.2): its far ring (one worker, while nothing is asked for) and
/// its near ring (two workers at most), both ahead of the listed ones.
const FAR: u8 = 2;
const NEAR: u8 = 3;
/// A draw or dispatch asks for it now ([`ready`]): ahead of the queued.
const REQUESTED: u8 = 4;
const MAKING: u8 = 5;

/// Workers at most on the chunk loader's near ring and far ring at once.
const NEAR_WORKERS: u64 = 2;
const FAR_WORKERS: u64 = 1;
/// Workers making the near ring's and the far ring's now.
static AHEAD_BUSY: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

struct Queue {
    queued: VecDeque<Arc<Pending>>,
    near: VecDeque<Arc<Pending>>,
    far: VecDeque<Arc<Pending>>,
    requested: VecDeque<Arc<Pending>>,
}

impl Queue {
    const fn new() -> Self {
        Self {
            queued: VecDeque::new(),
            near: VecDeque::new(),
            far: VecDeque::new(),
            requested: VecDeque::new(),
        }
    }

    /// Queues a pipeline, or puts a queued one among those asked for.
    /// Returns whether it is new to the queue, or `None` if nothing changed.
    fn push(&mut self, p: &Arc<Pending>, priority: u8) -> Option<bool> {
        let prev = p.queue_state.load(Ordering::Relaxed);
        if prev >= priority {
            return None;
        }
        p.queue_state.store(priority, Ordering::Relaxed);
        match priority {
            REQUESTED => self.requested.push_back(p.clone()),
            NEAR => self.near.push_back(p.clone()),
            FAR => self.far.push_back(p.clone()),
            _ => self.queued.push_back(p.clone()),
        }
        Some(prev == NOT_QUEUED)
    }

    /// The next to make and the state it was taken at.
    fn pop(&mut self, throttle: bool) -> Option<(Arc<Pending>, u8)> {
        // An entry can have been claimed by a title thread ([`claim`]), asked
        // for since, or dropped by the chunks ([`drop_ahead`]): passed over.
        fn front(q: &mut VecDeque<Arc<Pending>>, state: u8) -> bool {
            while let Some(p) = q.front() {
                if p.queue_state.load(Ordering::Relaxed) == state {
                    return true;
                }
                q.pop_front();
            }
            false
        }
        let busy = |i: usize| AHEAD_BUSY[i].load(Ordering::Relaxed);
        let (p, state) = if front(&mut self.requested, REQUESTED) {
            (self.requested.pop_front()?, REQUESTED)
        } else if busy(0) < NEAR_WORKERS && front(&mut self.near, NEAR) {
            (self.near.pop_front()?, NEAR)
        } else if busy(1) < FAR_WORKERS && !front(&mut self.near, NEAR) && front(&mut self.far, FAR) {
            (self.far.pop_front()?, FAR)
        } else if !throttle && front(&mut self.queued, QUEUED) {
            (self.queued.pop_front()?, QUEUED)
        } else {
            return None;
        };
        if state == NEAR || state == FAR {
            AHEAD_BUSY[usize::from(state == FAR)].fetch_add(1, Ordering::Relaxed);
        }
        p.queue_state.store(MAKING, Ordering::Relaxed);
        Some((p, state))
    }
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue::new());
static AVAILABLE: Condvar = Condvar::new();

/// Queues `p`, or puts it ahead of the queued for a draw that asks. Queue
/// changes and worker claims happen under the same lock.
fn start(p: &Arc<Pending>, priority: u8) {
    // An ask looks under the lock ([`Queue::push`]): a worker may be about
    // to release the pipeline it is making ([`Pending::make`]).
    if priority != REQUESTED && p.queue_state.load(Ordering::Relaxed) >= priority {
        return;
    }
    if !workers() {
        if p.queue_state.swap(MAKING, Ordering::Relaxed) == NOT_QUEUED {
            p.make();
        }
        return;
    }
    let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(new) = queue.push(p, priority) {
        if new {
            p.counted.fetch_add(1, Ordering::Relaxed);
            PEAK.fetch_max(WAITING.fetch_add(1, Ordering::Relaxed) + 1, Ordering::Relaxed);
        }
        AVAILABLE.notify_one();
    }
}

fn refresh_commit() {
    if super::commit::refresh() {
        // Pair with the mutex protecting pop/wait so recovery cannot be lost.
        let _queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        AVAILABLE.notify_all();
    }
}

fn next() -> (Arc<Pending>, u8) {
    let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        // The last busy worker can always take another job. Requested and
        // Atlas work bypass this throttle. Never consume a deferred entry.
        let throttle = startup() && super::commit::limited() && BUSY.load(Ordering::Relaxed) != 0;
        if let Some(p) = queue.pop(throttle) {
            BUSY.fetch_add(1, Ordering::Relaxed);
            return p;
        }
        queue = AVAILABLE.wait(queue).unwrap_or_else(|e| e.into_inner());
    }
}

/// How many workers make pipelines: three quarters of the logical
/// processors, 2 to 24. A worker is busy for the whole of a compile (the
/// driver's compiler runs on the calling thread), and the whole set is
/// made while the title stands at its menu ([`holding_input`]), where it
/// has little to do itself. On a 32-thread PC (16 cores) the
/// driver's compiles run side by side, at a cost each: the 176 compute
/// pipelines over 0.2 s that one run made one or two at a time took 344 s
/// there, 427 s with eight in flight (1.24 times as long each)
/// and 710 s with 24 (an offline warm of that time on an empty cache, our
/// translation on the same threads, 2.06 times): 8 / 1.24 = 6.5 and
/// 24 / 2.06 = 11.7 compiles' worth at once. Offline, 32 threads made the
/// 83,579 listed pipelines anew in 253 s.
fn worker_count() -> usize {
    let logical = std::thread::available_parallelism().map_or(4, |n| n.get());
    let env_val = std::env::var("LARP_PRELOAD_THREADS")
        .or_else(|_| std::env::var("LARP_PRELOAD_CPU"))
        .ok();
    let workers = match env_val.as_deref().map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("low") => (logical / 4).max(1),
        Some("medium" | "med") => (logical / 2).max(2),
        Some("high") => (logical * 3 / 4).clamp(2, 24),
        Some("max" | "full") => logical.clamp(2, 32),
        Some(n) => n.parse::<usize>().ok().map(|v| v.clamp(1, 32)).unwrap_or((logical * 3 / 4).clamp(2, 24)),
        None => (logical * 3 / 4).clamp(2, 24),
    };
    tracing::info!(workers, "host pipeline workers: started");
    workers
}

/// The pipeline workers' stack size, if not the default (2 MiB).
///
/// The host driver compiles on these threads: under Wine, vkd3d-proton's
/// DXIL to SPIR-V translation recurses deep enough to pass 2 MiB on some of
/// the title's programs (taken from the Darner fork, `0a7cc751e`).
/// `LARP_WORKER_STACK_MB=<n>` sets it (`0`: the default); unset, 64 MiB
/// under Wine, the default elsewhere. Reserved, not committed: it costs
/// address space, not memory.
fn worker_stack() -> Option<usize> {
    let mb = std::env::var("LARP_WORKER_STACK_MB").ok().and_then(|v| v.trim().parse::<usize>().ok());
    match mb {
        Some(0) => None,
        Some(mb) => Some(mb.min(1024) << 20),
        None => crate::host::on_wine().then_some(64 << 20),
    }
}

/// Starts the workers ([`worker_count`]) on first use.
fn workers() -> bool {
    static RUNNING: OnceLock<bool> = OnceLock::new();
    *RUNNING.get_or_init(|| {
        let mut running = false;
        let workers = worker_count();
        for i in 0..workers {
            let mut builder = std::thread::Builder::new().name(format!("larp-pipelines-{i}"));
            if let Some(stack) = worker_stack() {
                builder = builder.stack_size(stack);
            }
            let spawned = builder.spawn(|| {
                    // Below the title's own threads (loading, recording).
                    // SAFETY: a plain call on our own thread.
                    unsafe {
                        use windows::Win32::System::Threading::*;
                        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
                    }
                    loop {
                        let asked = Instant::now();
                        let (p, state) = next();
                        let began = Instant::now();
                        if state == REQUESTED {
                            timed_make(&p, false);
                        } else {
                            BACKGROUND.set(state == QUEUED);
                            p.make();
                            BACKGROUND.set(false);
                        }
                        BUSY.fetch_sub(1, Ordering::Relaxed);
                        let ns = |d: Duration| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX);
                        WORKER_NS[0].fetch_add(ns(began - asked), Ordering::Relaxed);
                        WORKER_NS[1].fetch_add(ns(began.elapsed()), Ordering::Relaxed);
                        if state == NEAR || state == FAR {
                            // A ring's worker is free: one waiting may take the next.
                            {
                                let _queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
                                AHEAD_BUSY[usize::from(state == FAR)].fetch_sub(1, Ordering::Relaxed);
                            }
                            AVAILABLE.notify_one();
                            if matches!(p.made.get(), Some(Some(_))) {
                                super::chunks::made_ahead();
                            }
                        }
                        finished(&p);
                    }
                });
            if let Err(e) = spawned {
                tracing::warn!(error = %e, "host pipeline workers: one not started");
            } else {
                WORKERS.fetch_add(1, Ordering::Relaxed);
                running = true;
            }
        }
        running
    })
}

/// The workers' time since the start, in ns: waiting for a pipeline to
/// make, and making them (of which the translations' and the host's are
/// `TRANSLATION_NS` and the blobs' counts). Read by [`say_drained`].
static WORKER_NS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// The most pipelines waiting at once since the workers last ran out.
static PEAK: AtomicU64 = AtomicU64::new(0);

/// The workers ran out of work: the "host pipelines: all made" line, after
/// a batch of 10 or more.
fn say_drained() {
    use super::blobs::{LOADED, MADE};
    if PEAK.swap(0, Ordering::Relaxed) >= 10 {
        tracing::debug!(
            made = MADE.load(Ordering::Relaxed),
            loaded = LOADED.load(Ordering::Relaxed),
            made_by_title_threads = MADE_HERE.load(Ordering::Relaxed),
            kept_for_draws = KEPT_FOR_DRAWS.load(Ordering::Relaxed),
            kept_compute = KEPT_COMPUTE.load(Ordering::Relaxed),
            released_unasked = RELEASED.load(Ordering::Relaxed),
            not_made_blob_on_disk = super::blobs::PASSED_OVER.load(Ordering::Relaxed),
            lasting_waits_kept = KEPT[0].load(Ordering::Relaxed),
            lasting_waits_lost = KEPT[1].load(Ordering::Relaxed),
            lasting_wait_ms = KEPT_MS.load(Ordering::Relaxed),
            created_graphics = CREATED[0].load(Ordering::Relaxed),
            created_compute = CREATED[1].load(Ordering::Relaxed),
            short_wait_episodes = SHORT[0].load(Ordering::Relaxed),
            short_wait_episode_ms = SHORT[1].load(Ordering::Relaxed),
            watchdog_feeds = FEEDS.load(Ordering::Relaxed),
            resident_gb = format_args!("{:.1}", crate::host::private_resident() as f64 / 1e9),
            workers_waiting_s = WORKER_NS[0].load(Ordering::Relaxed) / 1_000_000_000,
            workers_making_s = WORKER_NS[1].load(Ordering::Relaxed) / 1_000_000_000,
            translating_s = super::TRANSLATION_NS[0].load(Ordering::Relaxed) / 1_000_000_000,
            waiting_for_translations_s =
                super::TRANSLATION_NS[1].load(Ordering::Relaxed) / 1_000_000_000,
            "host pipelines: all made"
        );
    }
}

/// Breakable-glass alpha prepass pixel shader that crashes AMD's `amdxc64`
/// shader compiler on RX 9060 XT / 9070 XT (RDNA 3/4). Skipped automatically
/// on AMD GPUs unless `LARP_AMD_GLASS_PREPASS=1`.
const AMD_GLASS_PREPASS: &str = "cad3ecfdcdcf2a7d";

/// Shader hashes whose pipelines are skipped via `LARP_LEAVE_OUT=<hash>[,...]`.
fn leave_out() -> &'static [String] {
    static HASHES: OnceLock<Vec<String>> = OnceLock::new();
    HASHES.get_or_init(|| {
        std::env::var("LARP_LEAVE_OUT")
            .unwrap_or_default()
            .split(',')
            .map(|h| h.trim().to_ascii_lowercase())
            .filter(|h| h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit()))
            .collect()
    })
}

fn amd_glass_left_out(shaders: &[Arc<Shader>]) -> bool {
    static KEEP: OnceLock<bool> = OnceLock::new();
    if *KEEP.get_or_init(|| std::env::var_os("LARP_AMD_GLASS_PREPASS").is_some_and(|v| v == "1")) {
        return false;
    }
    static IS_AMD: OnceLock<bool> = OnceLock::new();
    let is_amd = *IS_AMD.get_or_init(|| crate::host::host().is_some_and(|h| h.is_amd()));
    is_amd && shaders.iter().any(|s| s.hash.eq_ignore_ascii_case(AMD_GLASS_PREPASS))
}

/// Mesh program at whose `DispatchMesh` AMD's RX 9000 driver loses the device
/// (page fault, 0x887A0006): every GPU crash record with breadcrumbs from an
/// RX 9000 card that stopped at one of two programs stopped at this one or at
/// [`AMD_MESH_ASKED`] (larp-amd #65 on an RX 9060 XT, play logs 18 and 20 at the
/// gun shop; wizardslop #10, the zoom-in at the bachelor party). Left out by
/// default on an RX 9000 card ([`amd_leave_out`]).
const AMD_MESH_RX9000: &str = "06a8af4c912176a2";

/// The other mesh program such records stopped at (larp-amd #68 on an RX 9070 XT,
/// play log 17). Fewer reports: left out only when `LARP_AMD_LEAVE_OUT` names it.
const AMD_MESH_ASKED: &str = "4cc64e0e379e2541";

/// Whether an AMD card's PCI device id is an RX 9000 card (RDNA 4: Navi 48
/// 0x7550, Navi 44 0x7590), by the id and not by its driver.
fn amd_rx9000(device_id: u32) -> bool {
    device_id & 0xff00 == 0x7500
}

/// The programs `LARP_AMD_LEAVE_OUT` leaves out on an AMD card: unset or
/// `default`, [`AMD_MESH_RX9000`] on an RX 9000 card and none on others; `off`
/// (or `0`, `none`), none; else a list of `default`, `on` (or `1`: that
/// program on any AMD card, an RX 7000 too) and 16-digit hashes, as
/// `default,4cc64e0e379e2541`. A list without `default` replaces it.
fn amd_leave_out_list(value: Option<&str>, rx9000: bool) -> Vec<String> {
    let value = value.map(str::trim).filter(|v| !v.is_empty()).unwrap_or("default");
    if matches!(value.to_ascii_lowercase().as_str(), "off" | "0" | "none") {
        return Vec::new();
    }
    let mut list = Vec::new();
    for token in value.split(',').map(|t| t.trim().to_ascii_lowercase()) {
        let add = match token.as_str() {
            "default" if rx9000 => AMD_MESH_RX9000.to_owned(),
            "default" => continue,
            "on" | "1" => AMD_MESH_RX9000.to_owned(),
            h if h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit()) => token,
            _ => continue,
        };
        if !list.contains(&add) {
            list.push(add);
        }
    }
    list
}

/// [`amd_leave_out_list`] for this host: none on a card that is not AMD's.
fn amd_leave_out() -> &'static [String] {
    static HASHES: OnceLock<Vec<String>> = OnceLock::new();
    HASHES.get_or_init(|| {
        let ids = crate::host::host().and_then(|h| h.adapter_ids());
        match ids {
            Some((0x1002, device)) => {
                amd_leave_out_list(std::env::var("LARP_AMD_LEAVE_OUT").ok().as_deref(), amd_rx9000(device))
            }
            _ => Vec::new(),
        }
    })
}

/// Why [`amd_leave_out`] leaves `hash` out, for the log.
fn amd_leave_out_why(hash: &str) -> &'static str {
    match hash {
        AMD_MESH_RX9000 => {
            "AMD RX 9000: the driver loses the device at this mesh program's dispatch (LARP_AMD_LEAVE_OUT=off draws it)"
        }
        AMD_MESH_ASKED => "AMD: named in LARP_AMD_LEAVE_OUT (mesh program of a second crash record)",
        _ => "AMD: named in LARP_AMD_LEAVE_OUT",
    }
}

/// Says once, at the first pipeline the host makes (at the start), which
/// programs' pipelines this run leaves out and why.
fn say_left_out() {
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| {
        let mut out: Vec<String> = Vec::new();
        for h in leave_out() {
            out.push(format!("{h} (named in LARP_LEAVE_OUT)"));
        }
        for h in amd_leave_out() {
            if !leave_out().contains(h) {
                out.push(format!("{h} ({})", amd_leave_out_why(h)));
            }
        }
        let glass_kept = std::env::var_os("LARP_AMD_GLASS_PREPASS").is_some_and(|v| v == "1");
        if crate::host::host().is_some_and(|h| h.is_amd()) && !glass_kept {
            out.push(format!(
                "{AMD_GLASS_PREPASS} (AMD amdxc64 breakable-glass prepass crash workaround, LARP_AMD_GLASS_PREPASS=1 keeps it)"
            ));
        }
        if out.is_empty() {
            tracing::info!("pipelines left out: none");
        } else {
            tracing::info!(
                count = out.len(),
                "pipelines left out (their draws and dispatches are skipped): {}",
                out.join("; ")
            );
        }
    });
}

fn left_out(shaders: &[Arc<Shader>]) -> Option<&'static str> {
    say_left_out();
    if !leave_out().is_empty() && shaders.iter().any(|s| leave_out().contains(&s.hash)) {
        return Some("named in LARP_LEAVE_OUT");
    }
    if let Some(s) = shaders.iter().find(|s| amd_leave_out().iter().any(|h| s.hash.eq_ignore_ascii_case(h))) {
        return Some(amd_leave_out_why(&s.hash.to_ascii_lowercase()));
    }
    if amd_glass_left_out(shaders) {
        return Some("AMD amdxc64 breakable-glass prepass crash workaround (LARP_AMD_GLASS_PREPASS=1 keeps it)");
    }
    None
}

// ---------------------------------------------------------------------------
// The pipeline chunk loader's side (`super::chunks`, `LARP_CHUNKS=1`).
// Atlas Package v2.2 (GPL-3.0-or-later), Atlas chunk loader and budget fix,
// laid on this module's own queue: pipelines made ahead by where the player
// stands are kept when made ([`Pending::resident`]), not counted in
// [`WAITING`] (no hold, no progress), and given back when far away.
// ---------------------------------------------------------------------------

/// Whether draws and dispatches are followed for the chunk loader (its
/// first asks, the frames each pipeline is used in): with `LARP_CHUNKS=1`
/// or `LARP_CHUNKS_ACTIVE=1`. Off, nothing here runs.
fn tracking() -> bool {
    static ON: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| super::chunks::on() || super::chunks::active_on());
    *ON
}

/// A draw or dispatch with `p` in `frame` ([`tracking`]).
fn used(p: &Pending, frame: u64) {
    let last = p.last_used.load(Ordering::Relaxed);
    if last != frame && p.last_used.compare_exchange(last, frame, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
        p.frames_used.fetch_add(1, Ordering::Relaxed);
        if last != u64::MAX && frame.saturating_sub(last) >= super::chunks::AGAIN_FRAMES {
            super::chunks::note_again(&p.key);
        }
    }
    if p.back.load(Ordering::Relaxed) && p.back.swap(false, Ordering::Relaxed) {
        super::chunks::note_back(&p.key, p.made.get().is_some());
    }
}

/// The title pipeline with `key`, if one was listed or created.
fn lookup(key: &str) -> Option<Arc<Pending>> {
    SHARED.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(key).cloned()
}

/// Whether the title stands at its menu, held until the queue is made
/// ([`holding_input`]).
pub(super) fn holding() -> bool {
    holding_input()
}

/// Whether the listed pipelines are all queued ([`listed`]).
pub(super) fn listed_queued() -> bool {
    LISTED_QUEUED.load(Ordering::Relaxed)
}

/// Whether the chunk loader runs in this run: not in a preload (it leaves
/// at the menu) nor when every listed pipeline is kept anyway
/// (`LARP_PIPELINE_KEEP_ALL`, `LARP_PIPELINE_BUILD_ALL`).
pub(super) fn chunks_take_over() -> bool {
    let preload = std::env::var_os("LARP_PRELOAD").is_some_and(|v| v != "0");
    let why = if preload {
        Some("a preload run (LARP_PRELOAD)")
    } else if keep_all() {
        Some("every listed pipeline is kept (LARP_PIPELINE_KEEP_ALL)")
    } else if build_all() {
        Some("every listed pipeline is built (LARP_PIPELINE_BUILD_ALL)")
    } else {
        None
    };
    if let Some(why) = why {
        tracing::info!(why, "pipeline chunks: not made ahead in this run");
    }
    why.is_none()
}

/// What the chunk loader's [`ahead`] did with a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ahead {
    /// Handed to the workers (or with them already): kept when made.
    Queued,
    /// Made already (or it cannot be made).
    Made,
    /// No pipeline of this run has the key (never listed nor created).
    Unknown,
}

/// Hands the pipeline with `key` to the workers in the chunk loader's near
/// or far ring, to be kept when made. A listed one waiting among the
/// queued (`QUEUED`, counted in [`WAITING`]) moves up and out of `WAITING`
/// (budget fix: in one run 10k of the Atlas's keys sat behind tens of
/// thousands of listed ones while the player drove past).
pub(super) fn ahead(key: &str, near: bool) -> Ahead {
    let Some(p) = lookup(key) else { return Ahead::Unknown };
    if p.made.get().is_some() {
        return Ahead::Made;
    }
    if p.shaders.is_empty() || super::skipped_shader(&p.shaders).is_some() || !workers() {
        return Ahead::Made;
    }
    let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    p.resident.store(true, Ordering::Relaxed);
    if p.made.get().is_some() {
        return Ahead::Made;
    }
    let priority = if near { NEAR } else { FAR };
    let prev = p.queue_state.load(Ordering::Relaxed);
    // Asked for, being made, or ahead at this priority already: kept when made.
    if prev >= priority {
        return Ahead::Queued;
    }
    queue.push(&p, priority);
    if prev == QUEUED
        && p.counted.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1)).is_ok()
        && WAITING.fetch_sub(1, Ordering::Relaxed) == 1
    {
        say_drained();
    }
    AVAILABLE.notify_one();
    Ahead::Queued
}

/// A host pipeline taken back by the chunk loader, let go when no list
/// recorded with it can still be in flight ([`GRAVE_FRAMES`]).
struct Graved(#[allow(dead_code)] Box<Option<HostPipeline>>);
// SAFETY: D3D12 objects are free-threaded (as for `Pending`).
unsafe impl Send for Graved {}

/// Frames a pipeline taken back is kept before it is let go: far past any
/// list recorded with it (the title keeps a few frames in flight).
const GRAVE_FRAMES: u64 = 120;
static GRAVE: Mutex<VecDeque<(u64, Graved)>> = Mutex::new(VecDeque::new());

/// Lets go of the pipelines in [`GRAVE`] old enough; how many remain.
pub(super) fn graved() -> usize {
    let now = crate::frame::current();
    let mut grave = GRAVE.lock().unwrap_or_else(|e| e.into_inner());
    while grave.front().is_some_and(|(at, _)| now.saturating_sub(*at) >= GRAVE_FRAMES) {
        grave.pop_front();
    }
    grave.len()
}

fn bury(taken: Box<Option<HostPipeline>>) {
    graved();
    GRAVE.lock().unwrap_or_else(|e| e.into_inner()).push_back((crate::frame::current(), Graved(taken)));
}

/// Drops a pipeline handed over by [`ahead`] that no draw has asked for
/// (the chunks, once it is out of range): off the queue if not made yet,
/// released if made. Whether it no longer counts as held ahead.
pub(super) fn drop_ahead(key: &str) -> bool {
    let Some(p) = lookup(key) else { return true };
    if p.computes() {
        return false;
    }
    let taken = {
        let _queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        if p.asked.load(Ordering::Relaxed) != u64::MAX {
            return false;
        }
        match p.queue_state.load(Ordering::Relaxed) {
            NEAR | FAR => {
                // Still queued: [`Queue::pop`] passes it over.
                p.queue_state.store(NOT_QUEUED, Ordering::Relaxed);
                p.resident.store(false, Ordering::Relaxed);
                return true;
            }
            MAKING if matches!(p.made.get(), Some(Some(_))) => {
                let taken = p.made.take();
                p.queue_state.store(NOT_QUEUED, Ordering::Relaxed);
                p.resident.store(false, Ordering::Relaxed);
                p.warmed.store(true, Ordering::Relaxed);
                taken
            }
            // Being made: looked at again at the next pass.
            MAKING if p.made.get().is_none() => return false,
            // Cannot be made, or not held: nothing to give back.
            _ => {
                p.resident.store(false, Ordering::Relaxed);
                return true;
            }
        }
    };
    let Some(taken) = taken else { return true };
    KEPT_FOR_DRAWS.fetch_sub(1, Ordering::Relaxed);
    bury(taken);
    true
}

/// Releases the graphics pipelines (not compute, not the quad mask
/// variants' bases kept by compile-all) idle `idle` frames or more that
/// `keep(key, frames_used, first_frame)` lets go: each stands as not made,
/// to be made again (from its blob) at its next ask or by the chunks
/// ahead of it. Their keys.
pub(super) fn release_idle(keep: &mut dyn FnMut(&str, u64, u64) -> bool, idle: u64) -> Vec<String> {
    if keep_all() {
        return Vec::new();
    }
    let now = crate::frame::current();
    let idle_now = |p: &Pending| {
        let last = p.last_used.load(Ordering::Relaxed);
        last != u64::MAX && now.saturating_sub(last) >= idle
    };
    let candidates: Vec<Arc<Pending>> = SHARED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|shared| {
            shared
                .values()
                .filter(|p| {
                    !p.computes()
                        && !p.lasting()
                        && p.asked.load(Ordering::Relaxed) != u64::MAX
                        && matches!(p.made.get(), Some(Some(_)))
                        && idle_now(p)
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let mut released = Vec::new();
    for p in candidates {
        if keep(&p.key, p.frames_used.load(Ordering::Relaxed), p.asked.load(Ordering::Relaxed)) {
            continue;
        }
        let taken = {
            let _queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
            // Asked for again meanwhile: kept.
            if !idle_now(&p) || p.queue_state.load(Ordering::Relaxed) != MAKING {
                continue;
            }
            let taken = p.made.take();
            p.queue_state.store(NOT_QUEUED, Ordering::Relaxed);
            p.resident.store(false, Ordering::Relaxed);
            taken
        };
        let Some(taken) = taken else { continue };
        p.released.fetch_add(1, Ordering::Relaxed);
        p.back.store(true, Ordering::Relaxed);
        KEPT_FOR_DRAWS.fetch_sub(1, Ordering::Relaxed);
        bury(taken);
        released.push(p.key.clone());
    }
    released
}

/// A pipeline asked for in this run, for `chunk-usage.tsv`.
pub(super) struct Usage {
    pub key: String,
    pub name: String,
    pub compute: bool,
    pub frames_used: u64,
    pub first: u64,
    /// The last frame it was used in (`u64::MAX` never).
    pub last: u64,
    pub held: bool,
    pub released: u64,
}

/// Every pipeline asked for in this run.
pub(super) fn usage() -> Vec<Usage> {
    let shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    let Some(shared) = shared.as_ref() else { return Vec::new() };
    shared
        .values()
        .filter(|p| p.asked.load(Ordering::Relaxed) != u64::MAX)
        .map(|p| Usage {
            key: p.key.clone(),
            name: p.shaders.iter().map(|s| format!("{} {}", s.stage, s.hash)).collect::<Vec<_>>().join(" + "),
            compute: p.computes(),
            frames_used: p.frames_used.load(Ordering::Relaxed),
            first: p.asked.load(Ordering::Relaxed),
            last: p.last_used.load(Ordering::Relaxed),
            held: matches!(p.made.get(), Some(Some(_))),
            released: p.released.load(Ordering::Relaxed),
        })
        .collect()
}

/// One window of `chunk-timeline.tsv`.
pub(super) struct Window {
    /// Pipelines asked for so far.
    pub asked: u64,
    /// Host pipelines held now: graphics, compute.
    pub held: [u64; 2],
    /// Used in the window; in nearly every frame of it (90%); in half of them.
    pub used: u64,
    pub always: u64,
    pub half: u64,
}

/// The window of `frames` frames since the last call (`prev`: each
/// pipeline's frames used then, by address).
pub(super) fn window(prev: &mut HashMap<usize, u64>, frames: u64) -> Window {
    let mut w = Window { asked: 0, held: [0; 2], used: 0, always: 0, half: 0 };
    let shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    let Some(shared) = shared.as_ref() else { return w };
    for p in shared.values() {
        if matches!(p.made.get(), Some(Some(_))) {
            w.held[usize::from(p.computes())] += 1;
        }
        if p.asked.load(Ordering::Relaxed) == u64::MAX {
            continue;
        }
        w.asked += 1;
        let now = p.frames_used.load(Ordering::Relaxed);
        let before = prev.insert(Arc::as_ptr(p) as usize, now).unwrap_or(0);
        let n = now.saturating_sub(before);
        if n > 0 {
            w.used += 1;
            if frames > 0 && n * 10 >= frames * 9 {
                w.always += 1;
            }
            if frames > 0 && n * 2 >= frames {
                w.half += 1;
            }
        }
    }
    w
}

/// `LARP_PRELOAD=1` (off unless set): the run only makes the pipelines the
/// list of earlier runs names, then leaves before any input, once the
/// list and the blobs are on disk; the next start finds them all and its
/// hold at the menu is short. `LARP_PRELOAD_FLUSH_S` (default 10): how long
/// it waits for the blob writer before leaving.
fn preload_done(made: u64) {
    super::blobs::save_created();
    let timeout = std::env::var("LARP_PRELOAD_FLUSH_S").ok().and_then(|s| s.parse().ok()).unwrap_or(120);
    if !super::blobs::flush(Duration::from_secs(timeout)) {
        tracing::error!("pipelines: preload cache incomplete, writer failed or timed out");
        std::process::exit(1);
    }
    if !super::blobs::complete() {
        tracing::warn!(made, "pipelines: preload partial, some cache entries could not be persisted");
        std::process::exit(2);
    }
    tracing::info!(made, "pipelines: preload done, leaving");
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_preload_includes_unseen_graphics_variants() {
        assert!(preload_variants(true, false, false));
        assert!(preload_variants(false, true, false));
        assert!(!preload_variants(false, true, true));
        assert!(!preload_variants(false, false, false));
    }

    #[test]
    fn parse_wait_budget_handles_opt_in_values() {
        assert_eq!(parse_wait_budget(None), None);
        assert_eq!(parse_wait_budget(Some("")), None);
        assert_eq!(parse_wait_budget(Some("0")), None);
        assert_eq!(parse_wait_budget(Some(" 0 ")), None);
        assert_eq!(parse_wait_budget(Some("-5")), None);
        assert_eq!(parse_wait_budget(Some("invalid")), None);
        assert_eq!(parse_wait_budget(Some("8")), Some(Duration::from_millis(8)));
        assert_eq!(parse_wait_budget(Some(" 12 ")), Some(Duration::from_millis(12)));
    }

    #[test]
    fn runtime_wait_budget_bounds_gameplay_without_blocking_startup() {
        // Before PHASES_READY (startup/loading), unset keeps full blocking preload behavior.
        assert_eq!(runtime_wait_budget(false, None, false), None);
        // Once gameplay is live (PHASES_READY), unset bounds waits to DEFAULT_RUNTIME_WAIT_BUDGET.
        assert_eq!(runtime_wait_budget(true, None, false), Some(DEFAULT_RUNTIME_WAIT_BUDGET));
        // Opt-in LARP_PIPELINE_BLOCK_ALL=1 restores unbounded blocking even during gameplay.
        assert_eq!(runtime_wait_budget(true, None, true), None);
        // Explicit LARP_PIPELINE_WAIT_MS takes precedence in both phases.
        assert_eq!(
            runtime_wait_budget(false, Some(Duration::from_millis(5)), false),
            Some(Duration::from_millis(5))
        );
        assert_eq!(
            runtime_wait_budget(true, Some(Duration::from_millis(20)), true),
            Some(Duration::from_millis(20))
        );
    }

    #[test]
    fn rx9000_by_device_id() {
        assert!(amd_rx9000(0x7550)); // RX 9070 XT, 9070 (Navi 48)
        assert!(amd_rx9000(0x7590)); // RX 9060 XT (Navi 44)
        assert!(!amd_rx9000(0x744c)); // RX 7900 XTX (Navi 31)
        assert!(!amd_rx9000(0x747e)); // RX 7800 XT (Navi 32)
        assert!(!amd_rx9000(0x73df)); // RX 6700 XT (Navi 22)
        assert!(!amd_rx9000(0x73bf)); // RX 6800 XT (Navi 21)
    }

    #[test]
    fn amd_leave_out_defaults_and_switch() {
        let rx9000 = |v: Option<&str>| amd_leave_out_list(v, true);
        let other = |v: Option<&str>| amd_leave_out_list(v, false);
        // Unset or default: the RX 9000 program on an RX 9000 card, none elsewhere.
        assert_eq!(rx9000(None), vec![AMD_MESH_RX9000]);
        assert_eq!(rx9000(Some("")), vec![AMD_MESH_RX9000]);
        assert_eq!(rx9000(Some("default")), vec![AMD_MESH_RX9000]);
        assert!(other(None).is_empty());
        assert!(other(Some("default")).is_empty());
        // off draws it.
        assert!(rx9000(Some("off")).is_empty());
        assert!(rx9000(Some(" 0 ")).is_empty());
        assert!(rx9000(Some("None")).is_empty());
        // on: the program on any AMD card (an RX 7000 tester).
        assert_eq!(other(Some("on")), vec![AMD_MESH_RX9000]);
        assert_eq!(other(Some("1")), vec![AMD_MESH_RX9000]);
        // The second program only when named, added to the default or alone.
        assert_eq!(rx9000(Some("default,4cc64e0e379e2541")), vec![AMD_MESH_RX9000, AMD_MESH_ASKED]);
        assert_eq!(other(Some("default,4CC64E0E379E2541")), vec![AMD_MESH_ASKED]);
        assert_eq!(rx9000(Some("4cc64e0e379e2541")), vec![AMD_MESH_ASKED]);
        assert_eq!(other(Some("on,4cc64e0e379e2541")), vec![AMD_MESH_RX9000, AMD_MESH_ASKED]);
        // Duplicates once; words and short hashes not understood are passed over.
        assert_eq!(rx9000(Some("default,on,06a8af4c912176a2,xyz,1234")), vec![AMD_MESH_RX9000]);
    }
}

#[cfg(test)]
mod pressure_tests {
    use super::*;

    #[test]
    fn concurrent_completion_has_one_last_job_and_consistent_totals() {
        let finished = Mutex::new(0);
        let waiting = AtomicU64::new(4096);
        let drained = AtomicU64::new(0);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..1024 {
                        if complete(&finished, &waiting) {
                            drained.fetch_add(1, Ordering::Relaxed);
                        }
                        let done = finished.lock().unwrap();
                        assert_eq!(*done + waiting.load(Ordering::Relaxed), 4096);
                    }
                });
            }
        });
        assert_eq!(drained.load(Ordering::Relaxed), 1);
        assert_eq!(waiting.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn throttled_queue_preserves_preload_work_and_serves_requests() {
        let mut queue = Queue::new();
        let preload = Arc::new(Pending::new(Vec::new(), None));
        let demand = Arc::new(Pending::new(Vec::new(), None));
        assert_eq!(queue.push(&preload, QUEUED), Some(true));
        assert!(queue.pop(true).is_none());
        assert_eq!(queue.push(&demand, REQUESTED), Some(true));
        assert_eq!(queue.pop(true).unwrap().1, REQUESTED);
        assert!(queue.pop(true).is_none());
        assert_eq!(preload.queue_state.load(Ordering::Relaxed), QUEUED);
        assert!(Arc::ptr_eq(&queue.pop(false).unwrap().0, &preload));
        assert!(queue.pop(false).is_none());
    }
}
