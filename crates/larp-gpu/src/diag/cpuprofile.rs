//! Where the process's CPU time goes (`LARP_CPU_PROFILE=1`, with the
//! diagnostic log on): a sampling profile written every [`WINDOW`].
//!
//! Every [`EVERY`] a thread of the log's own asks each thread for its CPU
//! cycles (without stopping it); a thread that ran for a good part of the
//! interval since ([`RAN_CYCLES`]) is unwound (`larp_loader::sample_thread`)
//! and its stack counted: by the function it was in (leaf) and by every
//! function on its stack (inclusive), each as `module+offset` of the
//! function's start. The block says, for the window, each busy thread's
//! CPU time, the share of the running samples per module and the functions
//! most often found: the title's own code, this layer's (translation,
//! copies, the system calls the title makes), the driver's or the system's.
//! What could move to the card is what this layer does on the CPU every
//! frame; the title's own code cannot.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use super::stallprobe::{PRESENT_THREAD, Sampler, sampler};

const EVERY: Duration = Duration::from_millis(25);
const WINDOW: Duration = Duration::from_secs(30);
/// Cycles since the last look that count a thread as running (some 4 ms of
/// the 25 at 4 GHz).
const RAN_CYCLES: u64 = 15_000_000;

fn on() -> bool {
    std::env::var("LARP_CPU_PROFILE").is_ok_and(|v| matches!(v.trim(), "1" | "on"))
}

#[derive(Default)]
struct Window {
    ticks: u64,
    running: u64,
    cpu_first: HashMap<u32, u64>,
    cpu_last: HashMap<u32, u64>,
    leaf: HashMap<usize, u64>,
    inclusive: HashMap<usize, u64>,
    per_thread: HashMap<u32, (u64, HashMap<usize, u64>)>,
    /// (callee, caller) function pairs found on the stacks, once per sample.
    edges: HashMap<(usize, usize), u64>,
}

impl Window {
    fn count(&mut self, sampler: &Sampler, id: u32, frames: &[u64]) {
        let Some(&first) = frames.first() else { return };
        self.running += 1;
        *self.leaf.entry((sampler.function_start)(first as usize)).or_insert(0) += 1;
        let mut seen = HashSet::new();
        let mut chain = Vec::with_capacity(frames.len());
        for (i, &pc) in frames.iter().enumerate() {
            // A return address is one past its call.
            let at = if i == 0 { pc as usize } else { (pc as usize).saturating_sub(1) };
            let f = (sampler.function_start)(at);
            seen.insert(f);
            chain.push(f);
        }
        let pairs: HashSet<(usize, usize)> = chain.windows(2).map(|w| (w[0], w[1])).filter(|(a, b)| a != b).collect();
        for pair in pairs {
            *self.edges.entry(pair).or_insert(0) += 1;
        }
        let thread = self.per_thread.entry(id).or_default();
        thread.0 += 1;
        for f in seen {
            *self.inclusive.entry(f).or_insert(0) += 1;
            *thread.1.entry(f).or_insert(0) += 1;
        }
    }

    fn report(&self, from_s: f64, to_s: f64, sampler: &Sampler) -> String {
        let secs = (to_s - from_s).max(0.001);
        let running = self.running.max(1) as f64;
        let pct = |n: u64| n as f64 * 100.0 / running;
        let cpu_ms = |id: &u32| {
            self.cpu_last.get(id).zip(self.cpu_first.get(id)).map_or(0.0, |(l, f)| l.saturating_sub(*f) as f64 / 1e4)
        };
        let total_ms: f64 = self.cpu_last.keys().map(cpu_ms).sum();
        let mut out = String::with_capacity(16 * 1024);
        let _ = writeln!(
            out,
            "CPU PROFILE t={from_s:.0}..{to_s:.0}s: {} running samples (every {} ms, {} looks); the process used {:.0} ms \
             of CPU = {:.1} cores",
            self.running,
            EVERY.as_millis(),
            self.ticks,
            total_ms,
            total_ms / 1e3 / secs
        );
        let frame = crate::frame::FRAME_THREAD.load(Relaxed);
        let present = PRESENT_THREAD.load(Relaxed);
        let mut threads: Vec<&u32> = self.cpu_last.keys().collect();
        threads.sort_by(|a, b| cpu_ms(b).total_cmp(&cpu_ms(a)));
        let _ = writeln!(out, "  busiest threads (CPU over the window, % of one core):");
        for id in threads.iter().take(12) {
            let role = if **id == frame {
                " [frame thread]"
            } else if **id == present {
                " [present thread]"
            } else {
                ""
            };
            let _ = writeln!(
                out,
                "    {id:>6} {:<28} {:>7.0} ms {:>5.1}%{role}",
                format!("\"{}\"", crate::stall::name_of(**id)),
                cpu_ms(id),
                cpu_ms(id) / 10.0 / secs
            );
        }
        let mut modules: HashMap<String, u64> = HashMap::new();
        for (f, n) in &self.leaf {
            let place = (sampler.locate)(*f);
            let module = place.split('+').next().unwrap_or(&place).to_owned();
            *modules.entry(module).or_insert(0) += n;
        }
        let mut modules: Vec<_> = modules.into_iter().collect();
        modules.sort_by(|a, b| b.1.cmp(&a.1));
        let text: Vec<String> = modules.iter().take(12).map(|(m, n)| format!("{m} {:.1}%", pct(*n))).collect();
        let _ = writeln!(out, "  where running threads were (module): {}", text.join(", "));
        let top = |map: &HashMap<usize, u64>, n: usize| {
            let mut v: Vec<(&usize, &u64)> = map.iter().collect();
            v.sort_by(|a, b| b.1.cmp(a.1));
            v.into_iter().take(n).map(|(f, c)| (*f, *c)).collect::<Vec<_>>()
        };
        let _ = writeln!(out, "  in this function (leaf), top 25:");
        for (f, n) in top(&self.leaf, 25) {
            let _ = writeln!(out, "    {:>5.1}% {}", pct(n), (sampler.locate)(f));
        }
        let _ = writeln!(out, "  on the stack (inclusive), top 40:");
        for (f, n) in top(&self.inclusive, 40) {
            let _ = writeln!(out, "    {:>5.1}% {}", pct(n), (sampler.locate)(f));
        }
        // The layer's own hottest functions, with what calls them and what they call.
        let exe = std::env::current_exe()
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let _ = writeln!(out, "  call graph of this layer's hottest functions (inclusive %; callers <, callees >):");
        let mut shown = 0;
        for (f, n) in top(&self.inclusive, 400) {
            if shown >= 25 || pct(n) > 90.0 {
                continue;
            }
            let place = (sampler.locate)(f);
            if !place.starts_with(&exe) {
                continue;
            }
            shown += 1;
            let mut callers: Vec<(usize, u64)> =
                self.edges.iter().filter(|((callee, _), _)| *callee == f).map(|((_, caller), c)| (*caller, *c)).collect();
            callers.sort_by(|a, b| b.1.cmp(&a.1));
            let mut callees: Vec<(usize, u64)> =
                self.edges.iter().filter(|((_, caller), _)| *caller == f).map(|((callee, _), c)| (*callee, *c)).collect();
            callees.sort_by(|a, b| b.1.cmp(&a.1));
            let _ = writeln!(out, "    {:>5.1}% {place}", pct(n));
            for (g, c) in callers.into_iter().take(4) {
                let _ = writeln!(out, "        < {:>5.1}% {}", pct(c), (sampler.locate)(g));
            }
            for (g, c) in callees.into_iter().take(6) {
                let _ = writeln!(out, "        > {:>5.1}% {}", pct(c), (sampler.locate)(g));
            }
        }
        let mut busy: Vec<(&u32, &(u64, HashMap<usize, u64>))> = self.per_thread.iter().collect();
        busy.sort_by(|a, b| b.1.0.cmp(&a.1.0));
        for (id, (n, funcs)) in busy.into_iter().take(5) {
            let _ = writeln!(
                out,
                "  thread {id} \"{}\": {n} running samples; on its stack, top 15:",
                crate::stall::name_of(*id)
            );
            for (f, c) in top(funcs, 15) {
                let _ = writeln!(out, "    {:>5.1}% {}", c as f64 * 100.0 / *n as f64, (sampler.locate)(f));
            }
        }
        out
    }
}

/// Starts the profile's thread; `send` writes a block into the log.
pub(super) fn start(send: impl Fn(String) + Send + 'static, running: fn() -> bool, started: Instant) {
    if !on() || sampler().is_none() {
        return;
    }
    tracing::info!("diagnostic log: CPU profile every {} s (LARP_CPU_PROFILE)", WINDOW.as_secs());
    let _ = std::thread::Builder::new().name("diag cpu profile".into()).spawn(move || {
        let Some(sampler) = sampler() else { return };
        // SAFETY: changes this thread's own priority.
        unsafe {
            use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL};
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
        }
        let mut ids = (sampler.threads)();
        let mut ids_at = Instant::now();
        let mut cycles: HashMap<u32, u64> = HashMap::new();
        let mut window = Window::default();
        let mut window_at = Instant::now();
        while running() {
            std::thread::sleep(EVERY);
            if ids_at.elapsed() >= Duration::from_secs(2) {
                ids = (sampler.threads)();
                ids_at = Instant::now();
                cycles.retain(|id, _| ids.contains(id));
            }
            for &id in &ids {
                let Some((now, cpu)) = (sampler.times)(id) else { continue };
                window.cpu_first.entry(id).or_insert(cpu);
                window.cpu_last.insert(id, cpu);
                let before = cycles.insert(id, now);
                if before.is_some_and(|b| now.saturating_sub(b) >= RAN_CYCLES)
                    && let Some((_, frames)) = (sampler.sample)(id)
                {
                    window.count(sampler, id, &frames);
                }
            }
            window.ticks += 1;
            if window_at.elapsed() >= WINDOW {
                let to = started.elapsed().as_secs_f64();
                let from = to - window_at.elapsed().as_secs_f64();
                send(window.report(from, to, sampler));
                window = Window::default();
                window_at = Instant::now();
            }
        }
    });
}
