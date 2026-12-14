//! What every thread does while no frame reaches the present: the cause of
//! a hitch, seen while it happens.
//!
//! A thread of the diagnostic log's own watches the count of presents. Once
//! none has come for [`START_MS`], it samples every thread of the process
//! every [`EVERY`]: the CPU time each has used and its unwound stack
//! (`larp_loader::sample_thread`, given at the start through
//! [`crate::stall_sampler`]). When the next present comes and the gap was
//! at least [`REPORT_MS`], it writes a STALL block into the log: the gap,
//! the waits our threads noted (`crate::stall`), and for the thread that
//! begins the title's frames, the thread that presents, and the threads
//! that used the most CPU meanwhile, the stacks they were found in and how
//! often. A thread busy for the whole gap is a CPU stall in that code; the
//! frame thread found in one wait for the whole gap says what it waited
//! on.
//!
//! Off with `LARP_STALL_PROBE=0`. Sampling suspends each thread for a few
//! microseconds and runs only while no frame comes.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// What samples the threads: their ids, one thread's CPU time (100 ns) and
/// stack, and an address as `module+rva`.
pub(crate) struct Sampler {
    pub(crate) threads: fn() -> Vec<u32>,
    pub(crate) sample: fn(u32) -> Option<(u64, Vec<u64>)>,
    pub(crate) locate: fn(usize) -> String,
    /// A thread's CPU cycles and CPU time (100 ns) so far, without stopping it.
    pub(crate) times: fn(u32) -> Option<(u64, u64)>,
    /// The start of the function holding an address.
    pub(crate) function_start: fn(usize) -> usize,
}

pub(super) fn sampler() -> Option<&'static Sampler> {
    SAMPLER.get()
}

static SAMPLER: OnceLock<Sampler> = OnceLock::new();

pub(crate) fn set(sampler: Sampler) {
    let _ = SAMPLER.set(sampler);
}

/// Presents counted ([`super::frame`]), and the thread that made the last.
pub(super) static PRESENTS: AtomicU64 = AtomicU64::new(0);
pub(super) static PRESENT_THREAD: AtomicU32 = AtomicU32::new(0);

/// No present for this long: sampling starts.
const START_MS: u64 = 100;
/// A gap at least this long is written.
const REPORT_MS: u64 = 180;
/// Between samples.
const EVERY: Duration = Duration::from_millis(20);
/// Samples of one stall at most (6 s), and stalls written in one run.
const MOST_SAMPLES: u32 = 300;
const MOST_REPORTS: u32 = 300;
/// Frames of a stack kept (from the innermost).
const DEPTH: usize = 18;
/// Busy threads listed besides the frame and present threads.
const BUSY_LISTED: usize = 6;
/// Stacks listed per thread.
const STACKS_LISTED: usize = 3;

fn on() -> bool {
    !matches!(std::env::var("LARP_STALL_PROBE").as_deref().map(str::trim), Ok("0" | "off"))
}

#[derive(Default)]
struct Thread {
    first_cpu: u64,
    last_cpu: u64,
    stacks: HashMap<Vec<u64>, u32>,
    seen: u32,
}

struct Stall {
    /// Seconds since the log began, at the last present.
    at_s: f64,
    ids: Vec<u32>,
    samples: u32,
    first_sample: Instant,
    last_sample: Instant,
    threads: HashMap<u32, Thread>,
    waits: Vec<String>,
    frame_thread: u32,
    present_thread: u32,
}

impl Stall {
    fn take(&mut self, sampler: &Sampler) {
        for &id in &self.ids {
            let Some((cpu, mut frames)) = (sampler.sample)(id) else { continue };
            frames.truncate(DEPTH);
            let t = self.threads.entry(id).or_insert_with(|| Thread { first_cpu: cpu, ..Thread::default() });
            t.last_cpu = cpu;
            t.seen += 1;
            *t.stacks.entry(frames).or_insert(0) += 1;
        }
        self.samples += 1;
        self.last_sample = Instant::now();
    }

    fn report(&self, gap_ms: u64, number: u32, start_ms: u64, locate: fn(usize) -> String) -> String {
        let sampled_ms = self.last_sample.duration_since(self.first_sample).as_secs_f64() * 1e3;
        let cpu_ms = |t: &Thread| t.last_cpu.saturating_sub(t.first_cpu) as f64 / 1e4;
        let mut out = String::with_capacity(8192);
        let _ = writeln!(
            out,
            "STALL #{number} after t={:.3}s: no frame presented for {gap_ms} ms; {} samples over the last {:.0} ms \
             (every {} ms from {start_ms} ms on); frame thread {}, present thread {}",
            self.at_s,
            self.samples,
            sampled_ms,
            EVERY.as_millis(),
            self.frame_thread,
            self.present_thread
        );
        for w in &self.waits {
            let _ = writeln!(out, "  our wait: {w}");
        }
        let mut busy: Vec<(&u32, &Thread)> = self
            .threads
            .iter()
            .filter(|(id, _)| **id != self.frame_thread && **id != self.present_thread)
            .collect();
        busy.sort_by(|a, b| cpu_ms(b.1).total_cmp(&cpu_ms(a.1)));
        let total_cpu: f64 = self.threads.values().map(cpu_ms).sum();
        let _ = writeln!(
            out,
            "  all {} threads used {total_cpu:.0} ms of CPU while sampled ({:.1} threads' worth)",
            self.threads.len(),
            if sampled_ms > 0.0 { total_cpu / sampled_ms } else { 0.0 }
        );
        let listed = [self.frame_thread, self.present_thread]
            .into_iter()
            .filter(|id| *id != 0)
            .filter_map(|id| self.threads.get(&id).map(|t| (id, t)))
            .chain(busy.into_iter().take(BUSY_LISTED).map(|(id, t)| (*id, t)));
        let mut done = Vec::new();
        for (id, t) in listed {
            if done.contains(&id) {
                continue;
            }
            done.push(id);
            let role = if id == self.frame_thread {
                " [frame thread]"
            } else if id == self.present_thread {
                " [present thread]"
            } else {
                ""
            };
            let _ = writeln!(
                out,
                "  thread {id} \"{}\"{role}: cpu {:.0} ms of the {sampled_ms:.0} ms sampled, {} distinct stacks",
                crate::stall::name_of(id),
                cpu_ms(t),
                t.stacks.len()
            );
            let mut stacks: Vec<(&Vec<u64>, &u32)> = t.stacks.iter().collect();
            stacks.sort_by(|a, b| b.1.cmp(a.1));
            for (frames, n) in stacks.into_iter().take(STACKS_LISTED) {
                let text: Vec<String> = frames.iter().map(|pc| locate(*pc as usize)).collect();
                let _ = writeln!(out, "    {n:>3}/{} {}", t.seen, text.join(" < "));
            }
        }
        out
    }
}

/// Starts the probe's thread; `send` writes a block into the log.
pub(super) fn start(send: impl Fn(String) + Send + 'static, running: fn() -> bool, started: Instant) {
    if !on() || SAMPLER.get().is_none() {
        return;
    }
    let _ = std::thread::Builder::new().name("diag stall probe".into()).spawn(move || {
        let Some(sampler) = SAMPLER.get() else { return };
        // Above the title's threads, so that its samples come on time while they are busy.
        // SAFETY: changes this thread's own priority.
        unsafe {
            use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        }
        let driving = std::env::var("KESTREL_DRIVE_PROFILE").as_deref() == Ok("1");
        let (start_ms,report_ms) = if driving { (72,90) } else { (START_MS,REPORT_MS) };
        let mut last = PRESENTS.load(Relaxed);
        let mut since = Instant::now();
        let mut stall: Option<Stall> = None;
        let mut reports = 0u32;
        while running() {
            std::thread::sleep(if stall.is_some() { EVERY } else { Duration::from_millis(10) });
            let now = PRESENTS.load(Relaxed);
            if now != last {
                let gap = since.elapsed().as_millis() as u64;
                if let Some(s) = stall.take()
                    && gap >= report_ms
                    && reports < MOST_REPORTS
                {
                    reports += 1;
                    send(s.report(gap, reports, start_ms, sampler.locate));
                }
                (last, since) = (now, Instant::now());
                continue;
            }
            if reports >= MOST_REPORTS || since.elapsed() < Duration::from_millis(start_ms) {
                continue;
            }
            let s = stall.get_or_insert_with(|| Stall {
                at_s: since.duration_since(started).as_secs_f64(),
                ids: (sampler.threads)(),
                samples: 0,
                first_sample: Instant::now(),
                last_sample: Instant::now(),
                threads: HashMap::new(),
                waits: crate::stall::waits(),
                frame_thread: crate::frame::FRAME_THREAD.load(Relaxed),
                present_thread: PRESENT_THREAD.load(Relaxed),
            });
            if s.samples < MOST_SAMPLES {
                s.take(sampler);
            }
        }
    });
}
