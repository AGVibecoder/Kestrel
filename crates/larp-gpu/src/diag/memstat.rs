//! Memory, disk and CPU for the diagnostic log ([`super`]): where the PC's
//! RAM is, how much of this process's memory Windows has moved out to the
//! page file and reads back (hard faults), how busy the disk is, and how
//! much CPU the process uses.
//!
//! Ported from Leonida's `overlay/memstat.rs` (REPOD, GPL-3.0-or-later),
//! with the system commit and the process's CPU added.
//!
//! Two parts:
//! - [`line`], once a second on the log's writer thread: the system's
//!   counters (PDH, by their English names so any Windows language works),
//!   this process's working set, private bytes, page faults, file reads and
//!   CPU time.
//! - [`map_line`], every ten seconds from a thread of its own at idle
//!   priority: a walk of this process's address space ([`VirtualQuery`]),
//!   its committed bytes by kind (private, mapped sections, images) and its
//!   largest allocations, each with the share of it that is in RAM now,
//!   estimated from up to [`SAMPLES`] pages asked about at once
//!   ([`K32QueryWorkingSetEx`]). What is committed and not in RAM is in the
//!   page file (or was never touched).
//!
//! Nothing of this runs unless the log does.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_IMAGE, MEM_MAPPED, MEM_PRIVATE, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS, VirtualQuery,
};
use windows_sys::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE, PDH_FMT_DOUBLE, PdhAddEnglishCounterW, PdhCollectQueryData, PdhGetFormattedCounterValue,
    PdhOpenQueryW,
};
use windows_sys::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, K32QueryWorkingSetEx, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    PSAPI_WORKING_SET_EX_INFORMATION,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessIoCounters, GetProcessTimes, IO_COUNTERS};

/// The system counters asked each second, by their English paths.
const COUNTERS: [&str; 13] = [
    "\\Memory\\Available MBytes",
    "\\Memory\\Pages Input/sec",
    "\\Memory\\Page Reads/sec",
    "\\Memory\\Pages Output/sec",
    "\\Memory\\Modified Page List Bytes",
    "\\Memory\\Standby Cache Normal Priority Bytes",
    "\\Paging File(_Total)\\% Usage",
    "\\PhysicalDisk(_Total)\\Disk Read Bytes/sec",
    "\\PhysicalDisk(_Total)\\Avg. Disk sec/Read",
    "\\PhysicalDisk(_Total)\\Current Disk Queue Length",
    "\\PhysicalDisk(_Total)\\% Idle Time",
    "\\Memory\\Committed Bytes",
    "\\Memory\\Commit Limit",
];

struct Pdh {
    query: isize,
    counters: Vec<Option<isize>>,
}

/// The PDH query, opened at the first line (`None`: PDH would not open).
static PDH: Mutex<Option<Option<Pdh>>> = Mutex::new(None);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn open_pdh() -> Option<Pdh> {
    // SAFETY: plain PDH calls with out-pointers to locals.
    unsafe {
        let mut query = core::mem::zeroed();
        if PdhOpenQueryW(core::ptr::null(), 0, &mut query) != 0 {
            return None;
        }
        let counters = COUNTERS
            .iter()
            .map(|path| {
                let mut counter = core::mem::zeroed();
                (PdhAddEnglishCounterW(query, wide(path).as_ptr(), 0, &mut counter) == 0).then_some(counter as isize)
            })
            .collect();
        PdhCollectQueryData(query);
        Some(Pdh { query: query as isize, counters })
    }
}

/// The system counters now, in [`COUNTERS`]' order (`None`: not there).
fn system_counters() -> Vec<Option<f64>> {
    let mut guard = PDH.lock().unwrap_or_else(|e| e.into_inner());
    let Some(pdh) = guard.get_or_insert_with(open_pdh) else {
        return vec![None; COUNTERS.len()];
    };
    // SAFETY: the query and counters were made by PDH above and live on.
    unsafe {
        PdhCollectQueryData(pdh.query as _);
        pdh.counters
            .iter()
            .map(|c| {
                let c = (*c)?;
                let mut value: PDH_FMT_COUNTERVALUE = core::mem::zeroed();
                (PdhGetFormattedCounterValue(c as _, PDH_FMT_DOUBLE, core::ptr::null_mut(), &mut value) == 0)
                    .then(|| value.Anonymous.doubleValue)
            })
            .collect()
    }
}

/// This process's counters at the last line: when, page faults, bytes and
/// operations read, CPU time (100 ns units, kernel + user).
static LAST: Mutex<Option<(Instant, u32, u64, u64, u64)>> = Mutex::new(None);

fn gb(bytes: f64) -> f64 {
    bytes / (1u64 << 30) as f64
}

fn filetime(t: FILETIME) -> u64 {
    (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
}

/// This process's CPU time so far, kernel and user, in 100 ns units.
fn cpu_time() -> u64 {
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: our own process, out-structures on the stack.
    let ok = unsafe { GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user) };
    if ok == 0 { 0 } else { filetime(kernel) + filetime(user) }
}

/// One line of memory, disk and CPU, for each second of the log.
pub(super) fn line() -> String {
    let c = system_counters();
    let v = |i: usize| c.get(i).copied().flatten();
    // SAFETY: out-structures of the sizes given, for this process.
    let (pmc, io) = unsafe {
        let mut pmc: PROCESS_MEMORY_COUNTERS_EX = core::mem::zeroed();
        pmc.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut pmc).cast::<PROCESS_MEMORY_COUNTERS>(), pmc.cb);
        let mut io: IO_COUNTERS = core::mem::zeroed();
        GetProcessIoCounters(GetCurrentProcess(), &mut io);
        (pmc, io)
    };
    let cpu = cpu_time();
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
    let now = Instant::now();
    let (faults, read_mb, read_ops, cpu_pct) = {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        let out = match *last {
            Some((at, f, b, o, t)) => {
                let secs = now.duration_since(at).as_secs_f64().max(0.001);
                (
                    f64::from(pmc.PageFaultCount.wrapping_sub(f)) / secs,
                    io.ReadTransferCount.saturating_sub(b) as f64 / secs / 1e6,
                    io.ReadOperationCount.saturating_sub(o) as f64 / secs,
                    cpu.saturating_sub(t) as f64 / 1e7 / secs * 100.0 / threads,
                )
            }
            None => (0.0, 0.0, 0.0, 0.0),
        };
        *last = Some((now, pmc.PageFaultCount, io.ReadTransferCount, io.ReadOperationCount, cpu));
        out
    };
    let num = |x: Option<f64>, f: &dyn Fn(f64) -> String| x.map_or_else(|| "?".to_owned(), f);
    format!(
        "mem: free={} working-set={:.1}G process-private-commit={:.1}G system-commit={}/{} faults={:.0}/s | from-pagefile={} ({} reads/s) \
         to-pagefile={} waiting-to-write={} standby={} pagefile-used={} | disk: read={} lat={} queue={} idle={} | \
         game-file-reads={:.1}MB/s ({:.0}/s) | cpu={:.0}% of {} threads",
        num(v(0), &|x| format!("{x:.0}MB")),
        gb(pmc.WorkingSetSize as f64),
        gb(pmc.PrivateUsage as f64),
        num(v(11), &|x| format!("{:.1}G", gb(x))),
        num(v(12), &|x| format!("{:.1}G", gb(x))),
        faults,
        num(v(1), &|x| format!("{:.1}MB/s", x * 4096.0 / 1e6)),
        num(v(2), &|x| format!("{x:.0}")),
        num(v(3), &|x| format!("{:.1}MB/s", x * 4096.0 / 1e6)),
        num(v(4), &|x| format!("{:.2}G", gb(x))),
        num(v(5), &|x| format!("{:.2}G", gb(x))),
        num(v(6), &|x| format!("{x:.0}%")),
        num(v(7), &|x| format!("{:.0}MB/s", x / 1e6)),
        num(v(8), &|x| format!("{:.1}ms", x * 1e3)),
        num(v(9), &|x| format!("{x:.0}")),
        num(v(10), &|x| format!("{:.0}%", x.min(100.0))),
        read_mb,
        read_ops,
        cpu_pct,
        threads,
    )
}

/// Pages asked about at most per walk ([`K32QueryWorkingSetEx`] takes them
/// in one call).
const SAMPLES: usize = 65_536;
/// The largest allocations named in the walk's line.
const LARGEST: usize = 8;

static WALKER: AtomicBool = AtomicBool::new(false);
/// The last walk's line, and when it was made.
static MAP: Mutex<Option<(Instant, String)>> = Mutex::new(None);

/// The latest address-space line, if one is newer than `fresher_than` ago.
pub(super) fn map_line(fresher_than: Duration) -> Option<String> {
    let map = MAP.lock().unwrap_or_else(|e| e.into_inner());
    map.as_ref().filter(|(at, _)| at.elapsed() < fresher_than).map(|(_, l)| l.clone())
}

/// Starts the walker thread once; it walks every ten seconds while
/// `running()` says so, and ends when it does not.
pub(super) fn start_walker(running: fn() -> bool) {
    if WALKER.swap(true, Relaxed) {
        return;
    }
    let spawned = std::thread::Builder::new().name("diag memory walk".into()).spawn(move || {
        // SAFETY: this thread's own priority.
        unsafe {
            use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_IDLE};
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_IDLE);
        }
        while running() {
            let began = Instant::now();
            let text = walk();
            let took = began.elapsed();
            *MAP.lock().unwrap_or_else(|e| e.into_inner()) =
                Some((Instant::now(), format!("{text} (walk took {} ms)", took.as_millis())));
            std::thread::sleep(Duration::from_secs(10).saturating_sub(took).max(Duration::from_secs(2)));
        }
        WALKER.store(false, Relaxed);
    });
    if spawned.is_err() {
        WALKER.store(false, Relaxed);
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Private = 0,
    Mapped = 1,
    Image = 2,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Private => "private",
            Kind::Mapped => "mapped",
            Kind::Image => "image",
        }
    }
}

struct Region {
    base: usize,
    size: usize,
    kind: Kind,
    /// Index into the allocations.
    alloc: usize,
}

/// Walks the address space once and says what is committed where and how
/// much of it is in RAM.
fn walk() -> String {
    let mut regions: Vec<Region> = Vec::new();
    // Allocation base -> (kind, committed bytes, regions).
    let mut allocs: Vec<(usize, Kind, usize, usize)> = Vec::new();
    let mut index: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    let mut at = 0usize;
    let mut walked = 0usize;
    loop {
        // SAFETY: VirtualQuery of our own address space into a local.
        let mut mbi: MEMORY_BASIC_INFORMATION = unsafe { core::mem::zeroed() };
        let got = unsafe { VirtualQuery(at as *const _, &mut mbi, size_of::<MEMORY_BASIC_INFORMATION>()) };
        if got == 0 || walked > 4_000_000 {
            break;
        }
        walked += 1;
        let base = mbi.BaseAddress as usize;
        let size = mbi.RegionSize;
        if mbi.State == MEM_COMMIT && mbi.Protect & (PAGE_NOACCESS | PAGE_GUARD) == 0 {
            let kind = match mbi.Type {
                MEM_PRIVATE => Some(Kind::Private),
                MEM_MAPPED => Some(Kind::Mapped),
                MEM_IMAGE => Some(Kind::Image),
                _ => None,
            };
            if let Some(kind) = kind {
                let ab = mbi.AllocationBase as usize;
                let alloc = *index.entry(ab).or_insert_with(|| {
                    allocs.push((ab, kind, 0, 0));
                    allocs.len() - 1
                });
                allocs[alloc].2 += size;
                allocs[alloc].3 += 1;
                regions.push(Region { base, size, kind, alloc });
            }
        }
        let next = base.saturating_add(size);
        if next <= at {
            break;
        }
        at = next;
    }

    // Sample pages spread evenly over everything committed.
    let total: usize = regions.iter().map(|r| r.size).sum();
    let stride = (total / SAMPLES).max(4096).next_multiple_of(4096);
    let mut samples: Vec<PSAPI_WORKING_SET_EX_INFORMATION> = Vec::with_capacity(SAMPLES + regions.len().min(SAMPLES));
    let mut owner: Vec<usize> = Vec::with_capacity(samples.capacity());
    let mut carry = 0usize;
    for (ri, r) in regions.iter().enumerate() {
        let mut off = carry;
        while off < r.size {
            // SAFETY: a plain struct of an address and flags.
            let mut s: PSAPI_WORKING_SET_EX_INFORMATION = unsafe { core::mem::zeroed() };
            s.VirtualAddress = (r.base + off) as *mut _;
            samples.push(s);
            owner.push(ri);
            off += stride;
        }
        carry = off - r.size;
    }
    let asked = !samples.is_empty()
        // SAFETY: the array and its byte size; the call fills in the flags.
        && unsafe {
            K32QueryWorkingSetEx(
                GetCurrentProcess(),
                samples.as_mut_ptr().cast(),
                (samples.len() * size_of::<PSAPI_WORKING_SET_EX_INFORMATION>()) as u32,
            ) != 0
        };

    // Sampled pages and those in RAM, by kind and by allocation.
    let mut by_kind = [(0usize, 0usize, 0usize); 3]; // committed bytes, sampled, resident
    let mut by_alloc = vec![(0usize, 0usize); allocs.len()];
    for r in &regions {
        by_kind[r.kind as usize].0 += r.size;
    }
    if asked {
        for (s, &ri) in samples.iter().zip(&owner) {
            // SAFETY: the union's flags word; bit 0 is "valid": in the working set.
            let valid = unsafe { s.VirtualAttributes.Flags } & 1 == 1;
            let r = &regions[ri];
            by_kind[r.kind as usize].1 += 1;
            by_kind[r.kind as usize].2 += usize::from(valid);
            by_alloc[r.alloc].0 += 1;
            by_alloc[r.alloc].1 += usize::from(valid);
        }
    }
    let share = |sampled: usize, resident: usize| {
        if sampled == 0 { "?".to_owned() } else { format!("{:.0}%", resident as f64 * 100.0 / sampled as f64) }
    };
    let mut out = format!(
        "memmap: committed {:.1}G in {} regions ({} allocations); in RAM now:",
        gb(total as f64),
        regions.len(),
        allocs.len()
    );
    for kind in [Kind::Private, Kind::Mapped, Kind::Image] {
        let (bytes, sampled, resident) = by_kind[kind as usize];
        out.push_str(&format!(" {} {:.1}G ({})", kind.name(), gb(bytes as f64), share(sampled, resident)));
    }
    // Small allocations of each kind summed: the per-page views of streamed
    // memory are thousands of 64 KiB ones.
    let (sn, sb) = allocs
        .iter()
        .filter(|a| a.1 as usize == Kind::Mapped as usize && a.2 < (16 << 20))
        .fold((0usize, 0usize), |(n, b), a| (n + 1, b + a.2));
    out.push_str(&format!("; mapped allocations under 16 MB: {sn} holding {:.2}G", gb(sb as f64)));
    let mut order: Vec<usize> = (0..allocs.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(allocs[i].2));
    out.push_str("; largest:");
    for &i in order.iter().take(LARGEST) {
        let (base, kind, bytes, nregions) = allocs[i];
        let (sampled, resident) = by_alloc[i];
        out.push_str(&format!(
            " [{base:#x} {} {:.2}G {} regions, {} in RAM]",
            kind.name(),
            gb(bytes as f64),
            nregions,
            share(sampled, resident)
        ));
    }
    out
}
