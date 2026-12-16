//! The live diagnostic log (`LARP_DIAG_LOG=1`; `=2` or `frames` adds a line
//! for every frame): one telemetry row a second, a line for every hitch
//! frame, the PC's memory and disk under each row, the process's memory
//! map every ten seconds and a summary every minute and at exit.
//!
//! Ported from Leonida's full diagnostic logger (`overlay/diag.rs` and
//! `overlay/memstat.rs` of REPOD, GPL-3.0-or-later) and fitted to this
//! layer's own counters: the frame line's per-second figures
//! (`crate::host`'s meter), the card's clock, the video memory groups,
//! `crate::hostmem`'s pools and the host pipelines.
//!
//! The file is `logs\diag-<date>-<time>.log` beside the install's `bin`
//! folder (or `LARP_DIAG_LOG_DIR`); the newest [`KEEP`] are kept.
//!
//! Off, a present reads one `OnceLock`. On, the present thread only
//! gathers counts it already has and formats a line; a thread of the log's
//! own at below-normal priority writes it, asks the system's counters
//! (PDH) and flushes once a second, so no file or PDH call stands in the
//! frame's way.

mod cpuprofile;
mod memstat;
mod stream;
mod stallprobe;

pub(crate) use stallprobe::{Sampler, set as set_sampler};

use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, Once, OnceLock};
use std::time::{Duration, Instant};

/// Diagnostic logs kept in the folder; older ones are deleted at the start.
const KEEP: usize = 20;

/// A frame is a hitch when it took this much longer than the running
/// average, by both share and milliseconds.
const HITCH_SHARE: f64 = 1.5;
const HITCH_MS: f64 = 6.0;

/// 0 off, 1 rows and hitch frames, 2 rows and every frame.
fn mode() -> u8 {
    static MODE: OnceLock<u8> = OnceLock::new();
    *MODE.get_or_init(|| match std::env::var("LARP_DIAG_LOG").map(|v| v.trim().to_ascii_lowercase()) {
        Ok(v) if matches!(v.as_str(), "2" | "frames" | "all") => 2,
        Ok(v) if !matches!(v.as_str(), "" | "0" | "off" | "no" | "false") => 1,
        _ => 0,
    })
}

pub(crate) fn active_timing() -> bool { mode() != 0 }

static AIM_INPUT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Input intent at the last poll. A trigger can also mean brake in a vehicle.
/// The closure is never evaluated outside explicit frame diagnostics.
#[inline]
pub fn record_aim_input(read: impl FnOnce() -> (bool, bool, bool)) {
    if mode() != 2 { return; }
    let (mouse, pad, mapped) = read();
    AIM_INPUT.store(mouse as u8 | ((pad as u8) << 1) | ((mapped as u8) << 2), Relaxed);
}

#[derive(Default)]
struct AimFrames {
    previous: Option<(u8, f64)>,
    upload: [u64; 2],
}

impl AimFrames {
    fn sample(&mut self, input: u8, ms: f64, counters: [u64; 2]) -> (u8, bool, u64, u64) {
        let (old, last) = self.previous.replace((input, ms)).unwrap_or((input, ms));
        let [us, bytes] = [0,1].map(|i| counters[i].saturating_sub(self.upload[i]));
        self.upload = counters;
        (old ^ input, ms - last >= 15.0, us, bytes)
    }
}

#[test]
fn transition_uses_previous_frame_and_keeps_source_changes() {
    let mut trace = AimFrames::default();
    assert_eq!(trace.sample(0, 20.0, [10, 9]), (0, false, 10, 9));
    assert_eq!(trace.sample(5, 35.0, [15, 11]), (5, true, 5, 2));
    assert_eq!(trace.sample(5, 49.9, [15, 11]), (0, false, 0, 0));
    trace.upload = [0,0];
    assert_eq!(trace.sample(2, 20.0, [9, 42]), (7, false, 9, 42));
    assert_eq!(trace.sample(0, 39.0, [9, 42]), (2, true, 0, 0));
}

/// Whether the writer thread runs (the memory walker stops with it).
static RUNNING: AtomicBool = AtomicBool::new(false);

fn running() -> bool {
    RUNNING.load(Relaxed)
}

enum Msg {
    /// Lines to write as they are.
    Text(String),
    /// A second's row: written with the memory line under it, then flushed.
    Second(String),
    /// Flush and stop; answered when done.
    Finish(Sender<()>),
}

#[derive(Default)]
struct Summary {
    rows: u64,
    frames: u64,
    fps_sum: f64,
    fps_min: f64,
    fps_max: f64,
    worst_ms: f64,
    hitches: u64,
    /// Frames longer than 33.3, 50 and 100 ms.
    over: [u64; 3],
    peak_draws: f64,
    peak_prep: f64,
    peak_vram: u64,
    peak_shared: u64,
    peak_private_resident: u64,
}

struct State {
    stream: stream::Monitor,
    tx: Sender<Msg>,
    started: Instant,
    /// The present before, the draws and submission microseconds counted
    /// at it (the latter since the meter last took them).
    last: Option<Instant>,
    drawn: u64,
    submission_us: [u64; 2],
    breakdown: crate::gpu8::Meter,
    /// The running average frame time, ms (hitch frames count at most
    /// twice the average, so one hitch does not hide the next).
    average_ms: f64,
    aim: AimFrames,
    /// This second's frame times, the most draws one frame made, hitches.
    times: Vec<f32>,
    most_draws: u64,
    hitches: u32,
    summary: Summary,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// One second of the frame line's figures (`crate::host`'s meter), each
/// per frame.
pub(crate) struct Second {
    pub(crate) fps: f64,
    pub(crate) ms: f64,
    pub(crate) prep_ms: f64,
    pub(crate) copy_ms: f64,
    pub(crate) copy_mb: f64,
    pub(crate) gpu_wait_ms: f64,
    pub(crate) back_ms: f64,
    pub(crate) back_mb: f64,
    pub(crate) draws: f64,
    pub(crate) dropped: f64,
    pub(crate) indirect: f64,
    pub(crate) busy_percent: f64,
}

/// One of the title's frames reached the host's present: `drawn` is the
/// draws counted so far, `submission_us` the microseconds of preparing and
/// of waiting for the card since the meter last took them.
pub(crate) fn frame(drawn: u64, submission_us: [u64; 2]) {
    let mode = mode();
    if mode == 0 {
        return;
    }
    stallprobe::PRESENTS.fetch_add(1, Relaxed);
    // SAFETY: a plain query.
    let me = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    if stallprobe::PRESENT_THREAD.load(Relaxed) != me {
        stallprobe::PRESENT_THREAD.store(me, Relaxed);
    }
    let mut held = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if held.is_none() {
        static TRIED: Once = Once::new();
        let mut started = None;
        TRIED.call_once(|| started = start(drawn, submission_us));
        match started {
            Some(s) => *held = Some(s),
            None => return,
        }
    }
    let Some(s) = held.as_mut() else { return };
    let now = Instant::now();
    let draws = drawn.saturating_sub(s.drawn);
    let [prep, wait] = [0, 1].map(|i| submission_us[i].saturating_sub(s.submission_us[i]) as f64 / 1e3);
    s.drawn = drawn;
    s.submission_us = submission_us;
    let Some(before) = s.last.replace(now) else { return };
    let ms = now.duration_since(before).as_secs_f64() * 1e3;
    s.times.push(ms as f32);
    s.most_draws = s.most_draws.max(draws);
    for (i, limit) in [1000.0 / 30.0, 50.0, 100.0].into_iter().enumerate() {
        if ms > limit {
            s.summary.over[i] += 1;
        }
    }
    s.summary.worst_ms = s.summary.worst_ms.max(ms);
    let average = s.average_ms;
    let hitch = average > 0.0 && ms > average * HITCH_SHARE && ms - average > HITCH_MS;
    if hitch {
        s.hitches += 1;
        s.summary.hitches += 1;
    }
    let stages = s.breakdown.sample(hitch || ms >= 50.0);
    if hitch || mode == 2 || ms >= 50.0 {
        let detail = if mode == 2 {
            let input = AIM_INPUT.load(Relaxed);
            let counts = crate::host::PREPARING.each_ref().map(|n| n.load(Relaxed));
            let (edges, spike, us, bytes) = s.aim.sample(input, ms, counts);
            format!(" input={input} edges={edges} spike15={} upload_us={us} upload_bytes={bytes}", spike as u8)
        } else {
            String::new()
        };
        let t = s.started.elapsed().as_secs_f64();
        let _ = s.tx.send(Msg::Text(format!(
            "  {} t={t:.3}s frame={ms:.1}ms (avg {average:.1}) draws={draws} prep={prep:.1}ms gpu-wait={wait:.1}ms{detail}{stages}\n",
            if hitch { "HITCH" } else if mode == 2 { "f" } else { "SLOW" },
        )));
    }
    s.average_ms = if average == 0.0 { ms } else { average * 0.9 + ms.min(average * 2.0) * 0.1 };
}

/// The meter's second was counted (and its submission time taken): writes
/// the row.
pub(crate) fn second(x: &Second) {
    if mode() == 0 {
        return;
    }
    let mut held = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(s) = held.as_mut() else { return };
    s.submission_us = [0, 0];
    s.aim.upload = [0, 0];
    let mut times = std::mem::take(&mut s.times);
    times.sort_by(f32::total_cmp);
    let at = |share: f64| times.get(((times.len().max(1) - 1) as f64 * share).round() as usize).copied().unwrap_or(0.0);
    let (p50, p99, worst) = (at(0.5), at(0.99), times.last().copied().unwrap_or(0.0));
    let groups = crate::host::host().and_then(|h| h.video_memory_groups());
    let [vram, shared] = groups.map_or([[0u64; 4]; 2], |g| g);
    let resident = crate::host::private_resident();
    let [made, loaded, making, waiting] = crate::pipeline::host_counts();
    let gb = |b: u64| b as f64 / f64::from(1u32 << 30);
    let mut pools = String::new();
    let card = crate::hostmem::now().largest(crate::hostmem::Place::Card);
    let stream = s.stream.row(x.fps, &card);
    for (pool, bytes) in card.into_iter().take(6) {
        let _ = write!(pools, " {}={:.2}G", pool.name(), gb(bytes));
    }
    let t = s.started.elapsed().as_secs_f64();
    let row = format!(
        "t={t:07.1}s | fps={:5.1} ms={:5.1} p50={p50:.1} p99={p99:.1} worst={worst:.1} hitches={} | prep={:.1}ms \
         (copies {:.1}ms {:.1}MB) gpu-wait={:.1}ms back={:.1}ms/{:.1}MB gpu-busy={:.0}% | draws={:.0} most={} \
         dropped={:.0} indirect={:.0} | vram={:.2}/{:.2}G shared={:.2}G pools:{pools} | ram(private in RAM)={:.2}G | \
         pipelines={} making={making} queued={} fg=+{} | {stream}\n",
        x.fps,
        x.ms,
        s.hitches,
        x.prep_ms,
        x.copy_ms,
        x.copy_mb,
        x.gpu_wait_ms,
        x.back_ms,
        x.back_mb,
        x.busy_percent,
        x.draws,
        s.most_draws,
        x.dropped,
        x.indirect,
        gb(vram[1]),
        gb(vram[0]),
        gb(shared[1]),
        gb(resident),
        made + loaded,
        waiting.saturating_sub(making),
        crate::dlssfg::generated_each(),
    );
    let _ = s.tx.send(Msg::Second(row));
    let m = &mut s.summary;
    m.fps_min = if m.rows == 0 { x.fps } else { m.fps_min.min(x.fps) };
    m.fps_max = m.fps_max.max(x.fps);
    m.fps_sum += x.fps;
    m.rows += 1;
    m.frames += times.len() as u64;
    m.peak_draws = m.peak_draws.max(x.draws);
    m.peak_prep = m.peak_prep.max(x.prep_ms);
    m.peak_vram = m.peak_vram.max(vram[1]);
    m.peak_shared = m.peak_shared.max(shared[1]);
    m.peak_private_resident = m.peak_private_resident.max(resident);
    if m.rows % 60 == 0 {
        let text = summary(m, t, "every minute");
        let _ = s.tx.send(Msg::Text(text));
    }
    times.clear();
    s.times = times;
    s.most_draws = 0;
    s.hitches = 0;
}

fn summary(m: &Summary, secs: f64, why: &str) -> String {
    let gb = |b: u64| b as f64 / f64::from(1u32 << 30);
    format!(
        "--- SUMMARY ({why}: {} rows, {secs:.0}s, {} frames) ---\n  fps: min={:.1} avg={:.1} max={:.1} | worst frame \
         {:.1}ms | hitches {} | frames over 33ms {} over 50ms {} over 100ms {}\n  peaks: draws/frame {:.0} prep {:.1}ms \
         vram {:.2}G shared {:.2}G ram(private in RAM) {:.2}G\n",
        m.rows,
        m.frames,
        m.fps_min,
        if m.rows > 0 { m.fps_sum / m.rows as f64 } else { 0.0 },
        m.fps_max,
        m.worst_ms,
        m.hitches,
        m.over[0],
        m.over[1],
        m.over[2],
        m.peak_draws,
        m.peak_prep,
        gb(m.peak_vram),
        gb(m.peak_shared),
        gb(m.peak_private_resident),
    )
}

/// Run by the CRT's exit functions: the summary and the last lines are
/// written. Not when the process is killed outright, but rows are flushed
/// every second, so they stay either way.
extern "C" fn finish_at_exit() {
    let Ok(mut held) = STATE.try_lock() else { return };
    let Some(s) = held.take() else { return };
    let _ = s.tx.send(Msg::Text(summary(&s.summary, s.started.elapsed().as_secs_f64(), "game exited")));
    let (done, wait) = channel();
    if s.tx.send(Msg::Finish(done)).is_ok() {
        let _ = wait.recv_timeout(Duration::from_secs(1));
    }
}

unsafe extern "C" {
    fn atexit(f: extern "C" fn()) -> i32;
}

/// The folder of the logs: `LARP_DIAG_LOG_DIR`, else `logs` beside the
/// install's `bin` folder (or beside the program).
fn logs_dir() -> Option<PathBuf> {
    let dir = match std::env::var_os("LARP_DIAG_LOG_DIR") {
        Some(d) => PathBuf::from(d),
        None => {
            let exe = std::env::current_exe().ok()?;
            let mut dir = exe.parent()?.to_path_buf();
            if dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("bin"))
                && let Some(up) = dir.parent()
            {
                dir = up.to_path_buf();
            }
            dir.join("logs")
        }
    };
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// The local date and time, as `YYYYMMDD-HHMMSS` and as a readable stamp.
fn local_stamp() -> (String, String) {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    // SAFETY: fills a structure on the stack.
    let t = unsafe {
        let mut t: SYSTEMTIME = core::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    (
        format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond),
        format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond),
    )
}

/// Deletes all but the newest [`KEEP`] diagnostic logs in `dir`.
fn prune(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut logs: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("diag-") && n.ends_with(".log"))
        })
        .collect();
    // The names sort by their date and time.
    logs.sort();
    let extra = logs.len().saturating_sub(KEEP);
    for old in &logs[..extra] {
        let _ = std::fs::remove_file(old);
    }
}

fn start(drawn: u64, submission_us: [u64; 2]) -> Option<State> {
    let Some(dir) = logs_dir() else {
        tracing::warn!("diagnostic log: no folder to write it to");
        return None;
    };
    prune(&dir);
    let (file_stamp, stamp) = local_stamp();
    let path = dir.join(format!("diag-{file_stamp}.log"));
    let file = match File::create(&path) {
        Ok(f) => f,
        Err(e) => {
            tracing::warn!(error = %e, path = %path.display(), "diagnostic log: could not create the file");
            return None;
        }
    };
    let (tx, rx) = channel();
    RUNNING.store(true, Relaxed);
    let root = dir.parent().map(Path::to_path_buf);
    let spawned = std::thread::Builder::new()
        .name("diag log".into())
        .spawn(move || writer(rx, BufWriter::with_capacity(1 << 16, file), stamp, root));
    if spawned.is_err() {
        RUNNING.store(false, Relaxed);
        return None;
    }
    memstat::start_walker(running);
    let started = Instant::now();
    let probe = tx.clone();
    stallprobe::start(move |text| drop(probe.send(Msg::Text(text))), running, started);
    let profile = tx.clone();
    cpuprofile::start(move |text| drop(profile.send(Msg::Text(text))), running, started);
    // SAFETY: registers a plain `extern "C"` function with the CRT's exit table.
    unsafe {
        atexit(finish_at_exit);
    }
    tracing::info!(path = %path.display(), every_frame = mode() == 2, "diagnostic log: writing one row a second");
    Some(State {
        stream: stream::Monitor::default(),
        tx,
        started,
        last: None,
        drawn,
        submission_us,
        breakdown: Default::default(),
        average_ms: 0.0,
        aim: AimFrames::default(),
        times: Vec::with_capacity(256),
        most_draws: 0,
        hitches: 0,
        summary: Summary::default(),
    })
}

/// What the rows and the lines under them say.
const LEGEND: &str = "--- LEGEND ---\n\
  row: fps and ms = the title's frames over the second; p50/p99/worst = frame times (ms) within the second;\n\
       hitches = frames over 1.5x the running average (and 6 ms more), each also has a HITCH line above its row\n\
       prep = ms per frame the submitting thread prepared submissions on the CPU (copies = title memory copied);\n\
       gpu-wait = ms per frame it stood waiting for the card; back = shader writes copied back to title memory;\n\
       gpu-busy = share of the second the card had work of ours queued (low with high ms: CPU/title bound)\n\
       draws = draws per frame, most = the most one frame drew; dropped = draws without a host pipeline;\n\
       stream pool = title allocator used/budget, streamed = tracked GPU textures, delta = change since previous row (MiB)\n\
       vram = card memory used/budget; shared = PC memory the card uses; pools = this layer's largest card pools;\n\
       ram = the process's private memory in RAM; pipelines = host pipelines made and loaded; fg = generated frames\n\
  HITCH/f line: the frame's time, the running average, draws, prep and gpu-wait of that frame alone\n\
  mem: free = RAM Windows has free; ws = the game's RAM; private = its commit; commit(sys) = system commit used/limit;\n\
       from-pagefile = pages read back from disk (high: the game's memory was pushed out of RAM: stutter);\n\
       to-pagefile = pages written out; waiting-to-write/standby = Windows lists; cpu = the game's share of all threads\n\
  disk: read MB/s, ms per read, queue length, idle %; game-file-reads = what the game itself read\n\
  memmap (every 10 s, when it changed): the game's memory by kind, how much of each is in RAM, the largest blocks\n\
  STALL block (no present for 180 ms or more; LARP_STALL_PROBE=0 turns it off): every thread sampled every 20 ms\n\
       from 100 ms on; for the frame thread, the present thread and the busiest threads: CPU used meanwhile and the\n\
       stacks found (n/samples, innermost first, module+offset). Busy all along = CPU work there; one wait = blocked on it\n\
  CPU PROFILE block (LARP_CPU_PROFILE=1, every 30 s): busiest threads' CPU, the modules and functions running threads\n\
       were found in (leaf) and on their stacks (inclusive), as module+offset of the function's start\n";

/// Which of Windows' heaps the process heap is, by the signature both kinds
/// keep 16 bytes into their header: the program's manifest asks for the
/// segment heap (`apps/larp/build.rs`).
fn heap_kind() -> &'static str {
    // SAFETY: the process heap's handle is the address of its header, which
    // is committed for as long as the process runs; one aligned u32 is read.
    let signature = unsafe {
        let heap = windows_sys::Win32::System::Memory::GetProcessHeap();
        if heap.is_null() { 0 } else { heap.cast::<u32>().add(4).read_volatile() }
    };
    match signature {
        0xDDEE_DDEE => "segment heap",
        0xFFEE_FFEE => "classic heap (slows down as it breaks up)",
        _ => "of an unknown kind",
    }
}

fn head(stamp: &str, root: Option<&Path>) -> String {
    let mut out = String::with_capacity(4096);
    let gb = |b: u64| b as f64 / f64::from(1u32 << 30);
    let _ = writeln!(
        out,
        "========================================================================\n\
         Leonida AMD diagnostic log ({}) - started {stamp}\n\
         ========================================================================",
        if mode() == 2 { "every frame" } else { "one row a second, hitch frames" }
    );
    let host = crate::host::host();
    let gpu = host.and_then(|h| h.adapter_name()).unwrap_or_else(|| "?".to_owned());
    let budget = host.and_then(|h| h.video_memory_groups()).map_or(0, |g| g[0][0]);
    let _ = writeln!(out, "GPU: {gpu} | card memory budget {:.1} GB", gb(budget));
    let _ = writeln!(out, "Process heap: {}", heap_kind());
    let _ = writeln!(
        out,
        "CPU: {} ({} threads) | RAM {:.1} GB | layer version {}",
        cpu_name().unwrap_or_else(|| "?".to_owned()),
        std::thread::available_parallelism().map_or(0, |n| n.get()),
        gb(total_ram()),
        env!("CARGO_PKG_VERSION"),
    );
    out.push_str("\n--- LARP_* environment ---\n");
    let mut vars: Vec<(String, String)> = std::env::vars().filter(|(k, _)| k.starts_with("LARP_")).collect();
    vars.sort();
    for (k, v) in vars {
        let _ = writeln!(out, "{k}={v}");
    }
    if let Some(root) = root {
        for name in ["options.ini", "launcher-settings.ini"] {
            if let Ok(text) = std::fs::read_to_string(root.join(name)) {
                let _ = write!(out, "\n--- {name} ---\n{}\n", text.trim_end());
            }
        }
    }
    out.push('\n');
    out.push_str(LEGEND);
    out.push_str("\n--- TELEMETRY ---\n");
    out
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn cpu_name() -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let key = wide("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0");
    let value = wide("ProcessorNameString");
    let mut buffer = [0u16; 256];
    let mut bytes = (buffer.len() * 2) as u32;
    // SAFETY: names ending in a nul, a buffer and its size in bytes.
    let r = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            core::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if r != 0 {
        return None;
    }
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..len]).trim().to_owned())
}

fn total_ram() -> u64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: a structure whose length is set, filled by the call.
    unsafe {
        let mut m: MEMORYSTATUSEX = core::mem::zeroed();
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut m) == 0 { 0 } else { m.ullTotalPhys }
    }
}

fn writer(rx: Receiver<Msg>, mut out: BufWriter<File>, stamp: String, root: Option<PathBuf>) {
    // SAFETY: this thread's own priority.
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
    let _ = out.write_all(head(&stamp, root.as_deref()).as_bytes());
    // The first memory line starts the counters' rates.
    let _ = memstat::line();
    let _ = out.flush();
    let mut last_map = String::new();
    while let Ok(msg) = rx.recv() {
        match msg {
            Msg::Text(text) => {
                let _ = out.write_all(text.as_bytes());
            }
            Msg::Second(row) => {
                let _ = out.write_all(row.as_bytes());
                let mem = memstat::line();
                let _ = writeln!(out, "  {mem}");
                if let Some(map) = memstat::map_line(Duration::from_secs(30))
                    && map != last_map
                {
                    let _ = writeln!(out, "  {map}");
                    last_map = map;
                }
                let _ = out.flush();
            }
            Msg::Finish(done) => {
                let _ = out.flush();
                let _ = done.send(());
                break;
            }
        }
    }
    let _ = out.flush();
    RUNNING.store(false, Relaxed);
}

#[cfg(test)]
mod disabled_tests {
    #[test]
    fn disabled_second_does_not_touch_diagnostic_state() {
        if super::mode() != 0 { return; }
        assert!(super::STATE.lock().unwrap().is_none());
        let row = super::Second {
            fps: 30., ms: 33., prep_ms: 2., copy_ms: 1., copy_mb: 5.,
            gpu_wait_ms: 0., back_ms: 0., back_mb: 0., busy_percent: 99.,
            draws: 6000., dropped: 0., indirect: 0.,
        };
        super::second(&row);
        assert!(super::STATE.lock().unwrap().is_none());
    }
}
