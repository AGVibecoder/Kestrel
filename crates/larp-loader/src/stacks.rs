//! Where every thread is: `LARP_STACKS=<seconds>[,<seconds>...]` prints
//! each thread's unwound stack as `module+rva` that many seconds after
//! [`dump_stacks_on_schedule`], to find what a title waits on.

use std::ffi::c_void;

use windows_sys::Wdk::System::Threading::{
    NtQueryInformationThread, ThreadBasicInformation, ThreadQuerySetWin32StartAddress,
};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, LocalFree};
use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT, CONTEXT_FULL_AMD64, GetThreadContext,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, GetCurrentThreadId, GetThreadDescription, OpenThread, ResumeThread,
    SuspendThread, THREAD_GET_CONTEXT, THREAD_QUERY_INFORMATION, THREAD_SUSPEND_RESUME,
};

use crate::crash::{MAX_FRAMES, locate};

/// Reads `LARP_STACKS` and, if set, starts a thread that prints every
/// thread's stack at each listed time (seconds from now).
pub fn dump_stacks_on_schedule() {
    let Ok(list) = std::env::var("LARP_STACKS") else {
        return;
    };
    let mut times: Vec<f64> = list
        .split(',')
        .filter_map(|t| t.trim().parse().ok())
        .collect();
    times.sort_by(f64::total_cmp);
    let start = std::time::Instant::now();
    std::thread::spawn(move || {
        for t in times {
            let at = std::time::Duration::from_secs_f64(t.max(0.0));
            std::thread::sleep(at.saturating_sub(start.elapsed()));
            dump_stacks();
        }
    });
}

/// This process's threads, all but the calling one ([`sample_thread`]).
pub fn thread_ids() -> Vec<u32> {
    // SAFETY: plain queries and a snapshot of this process's threads.
    let (me, process, snapshot) = unsafe {
        (
            GetCurrentThreadId(),
            GetCurrentProcessId(),
            CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0),
        )
    };
    let mut ids = Vec::new();
    if snapshot == INVALID_HANDLE_VALUE {
        return ids;
    }
    // SAFETY: zeroed is a valid THREADENTRY32; its size is set before use.
    let mut entry: THREADENTRY32 = unsafe { std::mem::zeroed() };
    entry.dwSize = size_of::<THREADENTRY32>() as u32;
    // SAFETY: `snapshot` is open; `entry` is sized.
    let mut more = unsafe { Thread32First(snapshot, &mut entry) } != 0;
    while more {
        if entry.th32OwnerProcessID == process && entry.th32ThreadID != me {
            ids.push(entry.th32ThreadID);
        }
        // SAFETY: as above.
        more = unsafe { Thread32Next(snapshot, &mut entry) } != 0;
    }
    // SAFETY: we opened it.
    unsafe { CloseHandle(snapshot) };
    ids
}

/// One thread of this process (not the calling one): the CPU time it has
/// used so far (kernel and user, in 100 ns units) and its unwound stack,
/// for the diagnostic log's stall probe. `None` once the thread is gone.
pub fn sample_thread(id: u32) -> Option<(u64, Vec<u64>)> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetThreadTimes;
    // SAFETY: opens a thread of our own process.
    let thread = unsafe {
        OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION, 0, id)
    };
    if thread.is_null() {
        return None;
    }
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: writes four FILETIMEs of an open thread.
    let timed = unsafe { GetThreadTimes(thread, &mut created, &mut exited, &mut kernel, &mut user) } != 0;
    let ticks = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    let cpu = if timed { ticks(kernel) + ticks(user) } else { 0 };
    let (frames, _) = frames_of(thread);
    // SAFETY: we opened it.
    unsafe { CloseHandle(thread) };
    Some((cpu, frames))
}

/// One thread's CPU cycles and CPU time (100 ns, kernel and user) so far,
/// without stopping it: the diagnostic log's CPU profile asks every thread
/// and unwinds only those that ran.
pub fn thread_times(id: u32) -> Option<(u64, u64)> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetThreadTimes, THREAD_QUERY_LIMITED_INFORMATION};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryThreadCycleTime(thread: HANDLE, cycles: *mut u64) -> i32;
    }
    // SAFETY: opens a thread of our own process for queries.
    let thread = unsafe { OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, id) };
    if thread.is_null() {
        return None;
    }
    let mut cycles = 0u64;
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: plain queries of an open thread into locals.
    let ok = unsafe {
        QueryThreadCycleTime(thread, &mut cycles) != 0
            && GetThreadTimes(thread, &mut created, &mut exited, &mut kernel, &mut user) != 0
    };
    // SAFETY: we opened it.
    unsafe { CloseHandle(thread) };
    let ticks = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    ok.then(|| (cycles, ticks(kernel) + ticks(user)))
}

/// The start of the function holding `pc` (from its image's unwind table),
/// or `pc` itself where there is none.
pub fn function_start(pc: usize) -> usize {
    let images = images();
    match images.entry_of(pc) {
        // SAFETY: an entry of a mapped image's table (the read lock keeps it mapped).
        Some((base, entry)) => base + unsafe { (*entry).begin } as usize,
        None => pc,
    }
}

/// A loaded image and its function table (`RUNTIME_FUNCTION`s, sorted by
/// start), read from its own headers.
struct Image {
    base: usize,
    end: usize,
    table: *const RuntimeFunction,
    count: usize,
}

// SAFETY: plain addresses into a mapped image, read under the lock.
unsafe impl Send for Image {}
// SAFETY: as above.
unsafe impl Sync for Image {}

/// `RUNTIME_FUNCTION` (winnt.h).
#[derive(Clone, Copy)]
#[repr(C)]
struct RuntimeFunction {
    begin: u32,
    end: u32,
    unwind: u32,
}

/// The loaded images, sorted by base. Our own copy of what
/// `RtlLookupFunctionEntry` reads: that reads the loader's inverted
/// function table, which a DLL load or unload rewrites, and a thread
/// suspended mid-rewrite left it half written for the unwinder, which
/// faulted (seen twice: the CPU profile took the game down at a loading
/// screen and at an alt-tab, reading 0x10057 and 0x110 inside ntdll). This
/// copy changes only under its write lock, taken by the loader's
/// notification of a load or unload (before the image is unmapped), and a
/// walk holds the read lock: no image it reads can go meanwhile. Never taken
/// with a thread suspended, which might hold it.
static IMAGES: std::sync::RwLock<Images> = std::sync::RwLock::new(Images(Vec::new()));

struct Images(Vec<Image>);

impl Images {
    fn insert(&mut self, base: usize) {
        let Err(at) = self.0.binary_search_by_key(&base, |i| i.base) else {
            return;
        };
        // SAFETY: `base` is a mapped image: one the loader has just
        // mapped, or one it lists, read under the write lock that its
        // unload's notification waits for.
        if let Some(image) = unsafe { image_at(base) } {
            self.0.insert(at, image);
        }
    }

    fn remove(&mut self, base: usize) {
        if let Ok(at) = self.0.binary_search_by_key(&base, |i| i.base) {
            self.0.remove(at);
        }
    }

    /// The image holding `pc`.
    fn image_of(&self, pc: usize) -> Option<&Image> {
        let at = self.0.partition_point(|i| i.base <= pc).checked_sub(1)?;
        let image = &self.0[at];
        (pc < image.end).then_some(image)
    }

    /// The image base and function table entry covering `pc`, if any.
    fn entry_of(&self, pc: usize) -> Option<(usize, *const RuntimeFunction)> {
        let image = self.image_of(pc)?;
        let rva = u32::try_from(pc - image.base).ok()?;
        // SAFETY: the image's own table, mapped while it is listed.
        let table = unsafe { std::slice::from_raw_parts(image.table, image.count) };
        let at = table.partition_point(|f| f.begin <= rva).checked_sub(1)?;
        let entry = &table[at];
        (rva < entry.end).then_some((image.base, std::ptr::from_ref(entry)))
    }
}

/// The image mapped at `base` and its function table, from its headers.
///
/// # Safety
/// `base` must be a mapped image.
unsafe fn image_at(base: usize) -> Option<Image> {
    // SAFETY: header fields of the mapped image (the caller's promise).
    let read32 = |at: usize| unsafe { (at as *const u32).read_unaligned() };
    // PE32+: e_lfanew at 0x3c; the optional header's magic at +0x18 of the
    // NT headers, SizeOfImage at +0x50, NumberOfRvaAndSizes at +0x84, the
    // exception directory (the 4th) at +0xa0.
    let nt = base + read32(base + 0x3c) as usize;
    if read32(nt) != 0x4550 || read32(nt + 0x18) & 0xffff != 0x20b {
        return None;
    }
    let size = read32(nt + 0x50) as usize;
    let (rva, bytes) = if read32(nt + 0x84) > 3 { (read32(nt + 0xa0), read32(nt + 0xa4)) } else { (0, 0) };
    let count = if rva == 0 || rva as usize + bytes as usize > size { 0 } else { bytes as usize / 12 };
    Some(Image { base, end: base + size, table: (base + rva as usize) as *const RuntimeFunction, count })
}

/// `LDR_DLL_NOTIFICATION_DATA` (the loaded and unloaded forms agree).
#[repr(C)]
struct DllNotification {
    flags: u32,
    full_name: *const c_void,
    base_name: *const c_void,
    base: *const c_void,
    size: u32,
}

/// The loader's call at a DLL's load (1) or unload (2); an unload's comes
/// before the image is unmapped.
unsafe extern "system" fn dll_notified(reason: u32, data: *const DllNotification, _context: *mut c_void) {
    if data.is_null() {
        return;
    }
    // SAFETY: the loader's notification data, valid for the call.
    let base = unsafe { (*data).base } as usize;
    let mut images = IMAGES.write().unwrap_or_else(|e| e.into_inner());
    match reason {
        1 => images.insert(base),
        2 => images.remove(base),
        _ => {}
    }
}

/// The loaded images, read once (and followed by the loader's
/// notifications from then on), under the read lock.
fn images() -> std::sync::RwLockReadGuard<'static, Images> {
    static FOLLOWED: std::sync::Once = std::sync::Once::new();
    FOLLOWED.call_once(|| {
        use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
        type Register = unsafe extern "system" fn(
            u32,
            unsafe extern "system" fn(u32, *const DllNotification, *mut c_void),
            *mut c_void,
            *mut *mut c_void,
        ) -> i32;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn K32EnumProcessModules(process: HANDLE, modules: *mut usize, bytes: u32, needed: *mut u32) -> i32;
        }
        // Held from before the notifications are followed to after the
        // list is read: a load or unload meanwhile waits, then is applied.
        let mut images = IMAGES.write().unwrap_or_else(|e| e.into_inner());
        let name: Vec<u16> = "ntdll.dll\0".encode_utf16().collect();
        // SAFETY: a lookup of ntdll, loaded for the process's life, and of
        // one of its exports, called with its documented signature.
        unsafe {
            let ntdll = GetModuleHandleW(name.as_ptr());
            if let Some(register) = GetProcAddress(ntdll, c"LdrRegisterDllNotification".as_ptr().cast()) {
                let register: Register = std::mem::transmute(register);
                let mut cookie = std::ptr::null_mut();
                register(0, dll_notified, std::ptr::null_mut(), &mut cookie);
            }
        }
        let mut bases = vec![0usize; 1024];
        loop {
            let mut needed = 0u32;
            // SAFETY: writes up to `bases`' size of module handles of this
            // process (the pseudo handle -1).
            let ok = unsafe {
                K32EnumProcessModules(-1isize as HANDLE, bases.as_mut_ptr(), (bases.len() * 8) as u32, &mut needed)
            } != 0;
            if !ok {
                bases.clear();
                break;
            }
            let n = needed as usize / 8;
            if n <= bases.len() {
                bases.truncate(n);
                break;
            }
            bases.resize(n + 64, 0);
        }
        for base in bases {
            images.insert(base);
        }
    });
    IMAGES.read().unwrap_or_else(|e| e.into_inner())
}

/// The most of a thread's stack copied for its unwinding, from `rsp` up.
const SNAPSHOT: usize = 256 << 10;

/// Copies this process's memory at `from` into `to`, as far as it can be
/// read; the bytes copied. Never faults: the kernel does the reading.
fn peek(from: usize, to: &mut [u8]) -> usize {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn ReadProcessMemory(process: HANDLE, from: *const c_void, to: *mut c_void, bytes: usize, read: *mut usize) -> i32;
    }
    let mut read = 0;
    // SAFETY: writes at most `to`'s length into it (the pseudo handle -1 is
    // this process).
    unsafe { ReadProcessMemory(-1isize as HANDLE, from as *const c_void, to.as_mut_ptr().cast(), to.len(), &mut read) };
    read.min(to.len())
}

/// A copy of part of a thread's stack, which lay at `at`.
struct Stack<'a> {
    at: usize,
    bytes: &'a [u8],
}

impl Stack<'_> {
    /// The word that lay at `address`, if it was copied.
    fn word(&self, address: u64) -> Option<u64> {
        let from = usize::try_from(address).ok()?.checked_sub(self.at)?;
        let word = self.bytes.get(from..from.checked_add(8)?)?;
        Some(u64::from_le_bytes(word.try_into().ok()?))
    }
}

impl Image {
    /// `N` bytes of the image at `rva`, if they are inside it.
    fn bytes<const N: usize>(&self, rva: usize) -> Option<[u8; N]> {
        if rva.checked_add(N)? > self.end - self.base {
            return None;
        }
        // SAFETY: inside the image, mapped while the read lock is held.
        Some(unsafe { ((self.base + rva) as *const [u8; N]).read_unaligned() })
    }

    fn entry_at(&self, rva: usize) -> Option<RuntimeFunction> {
        let word = |at: usize| Some(u32::from_le_bytes(self.bytes(rva + at)?));
        Some(RuntimeFunction { begin: word(0)?, end: word(4)?, unwind: word(8)? })
    }
}

/// Where a frame is: its registers, as instructions number them (`rsp` is
/// the 4th), and its instruction.
struct Frame {
    gpr: [u64; 16],
    rip: u64,
}

const RSP: usize = 4;

impl Frame {
    fn pop(&mut self, stack: &Stack) -> Option<u64> {
        let word = stack.word(self.gpr[RSP])?;
        self.gpr[RSP] = self.gpr[RSP].wrapping_add(8);
        Some(word)
    }

    /// Goes to the caller's frame by the unwind data of `entry`, the
    /// function of `image` holding `rip`. What `RtlVirtualUnwind` does, but
    /// from a copy of the stack and with every read checked: that one
    /// follows `rsp` and the frame register wherever they point, and after
    /// a wrongly guessed frame (code without unwind data) they pointed past
    /// the stack, which took the game down.
    fn unwind(&mut self, image: &Image, entry: RuntimeFunction, stack: &Stack) -> Option<()> {
        let mut entry = entry;
        let mut offset = (self.rip as usize).checked_sub(image.base + entry.begin as usize)?;
        // A function's data may continue in its parent's (chained).
        for _ in 0..32 {
            if entry.unwind & 1 != 0 {
                entry = image.entry_at(entry.unwind as usize & !1)?;
                continue;
            }
            let info = entry.unwind as usize;
            let [head, prolog, count, frame] = image.bytes(info)?;
            let count = usize::from(count);
            let code = |i: usize| image.bytes::<2>(info + 4 + 2 * i);
            let slot = |i: usize| Some(u64::from(u16::from_le_bytes(code(i)?)));
            let wide = |i: usize| Some(slot(i)? | slot(i + 1)? << 16);
            // The slots of the code `op` with `info` (1 for the epilog marks).
            let slots = |op: u8, info: u8| match op {
                1 => 2 + usize::from(info != 0),
                4 | 8 => 2,
                5 | 7 | 9 => 3,
                _ => 1,
            };
            let (frame_register, frame_offset) = (usize::from(frame & 15), u64::from(frame >> 4) * 16);
            // Saved registers lie from the frame register, once it is set.
            let mut based = frame_register != 0 && offset >= usize::from(prolog);
            let mut i = 0;
            while i < count && !based && frame_register != 0 {
                let [at, op] = code(i)?;
                based = op & 15 == 3 && offset >= usize::from(at);
                i += slots(op & 15, op >> 4);
            }
            let base = if based { self.gpr[frame_register].wrapping_sub(frame_offset) } else { self.gpr[RSP] };
            let mut i = 0;
            while i < count {
                let [at, op] = code(i)?;
                let (op, n) = (op & 15, op >> 4);
                // Not run yet where the thread stopped in the prolog.
                if offset >= usize::from(at) || op == 6 {
                    match op {
                        0 => self.gpr[usize::from(n)] = self.pop(stack)?,
                        1 => {
                            let size = if n == 0 { slot(i + 1)? * 8 } else { wide(i + 1)? };
                            self.gpr[RSP] = self.gpr[RSP].wrapping_add(size);
                        }
                        2 => self.gpr[RSP] = self.gpr[RSP].wrapping_add(u64::from(n) * 8 + 8),
                        3 => self.gpr[RSP] = self.gpr[frame_register].wrapping_sub(frame_offset),
                        4 => self.gpr[usize::from(n)] = stack.word(base.wrapping_add(slot(i + 1)? * 8))?,
                        5 => self.gpr[usize::from(n)] = stack.word(base.wrapping_add(wide(i + 1)?))?,
                        // An interrupt's frame: the whole of the caller's state.
                        10 => {
                            let at = self.gpr[RSP].wrapping_add(u64::from(n != 0) * 8);
                            self.rip = stack.word(at)?;
                            self.gpr[RSP] = stack.word(at.wrapping_add(24))?;
                            return Some(());
                        }
                        // Epilog marks and vector registers: no part of the walk.
                        _ => {}
                    }
                }
                i += slots(op, n);
            }
            if head >> 3 & 4 == 0 {
                self.rip = self.pop(stack)?;
                return Some(());
            }
            // The parent's entry follows the codes; its prolog is all run.
            entry = image.entry_at(info + 4 + 2 * (count + (count & 1)))?;
            offset = usize::MAX;
        }
        None
    }

    /// Goes to the caller's frame if the thread stopped in an epilog (part
    /// of the frame is gone already, which the unwind data does not tell):
    /// `add rsp` or `lea rsp`, pops, then a return or a jump out. `None`,
    /// with nothing changed, anywhere else.
    fn leave(&mut self, image: &Image, entry: &RuntimeFunction, stack: &Stack) -> Option<()> {
        let mut at = (self.rip as usize).checked_sub(image.base)?;
        let mut to = Frame { gpr: self.gpr, rip: self.rip };
        let byte = |at: usize| image.bytes::<1>(at).map(|b| b[0]);
        let signed8 = |at: usize| Some(byte(at)? as i8 as u64);
        let signed32 = |at: usize| Some(i32::from_le_bytes(image.bytes(at)?) as u64);
        match image.bytes::<3>(at)? {
            [0x48, 0x83, 0xc4] => {
                to.gpr[RSP] = to.gpr[RSP].wrapping_add(signed8(at + 3)?);
                at += 4;
            }
            [0x48, 0x81, 0xc4] => {
                to.gpr[RSP] = to.gpr[RSP].wrapping_add(signed32(at + 3)?);
                at += 7;
            }
            // lea rsp, [register + displacement]
            [rex @ (0x48 | 0x49), 0x8d, modrm] if modrm >> 3 & 7 == 4 && modrm & 7 != 4 && matches!(modrm >> 6, 1 | 2) => {
                let from = to.gpr[usize::from(modrm & 7 | (rex & 1) << 3)];
                let (by, len) = if modrm >> 6 == 1 { (signed8(at + 3)?, 4) } else { (signed32(at + 3)?, 7) };
                to.gpr[RSP] = from.wrapping_add(by);
                at += len;
            }
            _ => {}
        }
        for _ in 0..16 {
            let (register, len) = match image.bytes::<2>(at)? {
                [op @ 0x58..=0x5f, _] => (op & 7, 1),
                [0x41, op @ 0x58..=0x5f] => (op & 7 | 8, 2),
                _ => break,
            };
            to.gpr[usize::from(register)] = to.pop(stack)?;
            at += len;
        }
        let outside = |target: usize| !(entry.begin as usize..entry.end as usize).contains(&target);
        let out = match image.bytes::<2>(at)? {
            [0xc3 | 0xc2, _] | [0xf3, 0xc3] => true,
            [0xe9, _] => outside(at.wrapping_add(5).wrapping_add(signed32(at + 1)? as usize)),
            [0xeb, _] => outside(at.wrapping_add(2).wrapping_add(signed8(at + 1)? as usize)),
            // jmp [rip + displacement], as a tail call of an import
            [0xff, 0x25] => true,
            [0x48, 0xff] => byte(at + 2)? == 0x25,
            _ => false,
        };
        if !out {
            return None;
        }
        to.rip = to.pop(stack)?;
        *self = to;
        Some(())
    }
}

/// [`crate::crash::unwind_into`] by our copy of the function tables
/// ([`IMAGES`]) and a copy of the stack: reads nothing else, so that no
/// frame, however wrong, can fault.
fn unwind_by(images: &Images, mut context: CONTEXT, stack: &Stack, frames: &mut Vec<u64>) {
    let mut frame = Frame { gpr: [0; 16], rip: context.Rip };
    for (n, register) in frame.gpr.iter_mut().enumerate() {
        *register = *crate::crash::gpr(&mut context, n as u8);
    }
    frames.push(frame.rip);
    while frames.len() < MAX_FRAMES {
        let before = frame.gpr[RSP];
        let pc = frame.rip as usize;
        let found = images.image_of(pc).zip(images.entry_of(pc));
        let went = match found {
            Some((image, (_, entry))) => {
                // SAFETY: an entry of a mapped image's table (the read lock
                // keeps it mapped).
                let entry = unsafe { entry.read_unaligned() };
                // Only the innermost frame can be in an epilog: the others
                // are at a call.
                (frames.len() == 1 && frame.leave(image, &entry, stack).is_some())
                    || frame.unwind(image, entry, stack).is_some()
            }
            // A leaf function, or code with no table (our thunks): its
            // return address is at `rsp`.
            None => frame.pop(stack).map(|rip| frame.rip = rip).is_some(),
        };
        // A caller's frame is always further up.
        if !went || frame.rip == 0 || frame.gpr[RSP] <= before {
            break;
        }
        frames.push(frame.rip);
    }
}
/// `THREAD_BASIC_INFORMATION` (ntddk).
#[repr(C)]
struct BasicInfo {
    exit_status: i32,
    teb: *const usize,
    client_id: [usize; 2],
    affinity: usize,
    priority: i32,
    base_priority: i32,
}

/// `GetThreadContext` wants a 16-byte aligned context.
#[repr(C, align(16))]
struct Aligned(CONTEXT);

/// Prints every other thread's stack to stderr. Each thread is suspended
/// only while its registers and stack are copied into a buffer allocated
/// beforehand (it may hold the heap lock).
pub fn dump_stacks() {
    // SAFETY: plain queries and a snapshot of this process's threads.
    let (me, process, snapshot) = unsafe {
        (
            GetCurrentThreadId(),
            GetCurrentProcessId(),
            CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0),
        )
    };
    if snapshot == INVALID_HANDLE_VALUE {
        return;
    }
    let mut ids = Vec::new();
    // SAFETY: zeroed is a valid THREADENTRY32; its size is set before use.
    let mut entry: THREADENTRY32 = unsafe { std::mem::zeroed() };
    entry.dwSize = size_of::<THREADENTRY32>() as u32;
    // SAFETY: `snapshot` is open; `entry` is sized.
    let mut more = unsafe { Thread32First(snapshot, &mut entry) } != 0;
    while more {
        if entry.th32OwnerProcessID == process && entry.th32ThreadID != me {
            ids.push(entry.th32ThreadID);
        }
        // SAFETY: as above.
        more = unsafe { Thread32Next(snapshot, &mut entry) } != 0;
    }
    // SAFETY: we opened it.
    unsafe { CloseHandle(snapshot) };
    eprintln!("larp: stacks of {} threads", ids.len());
    for id in ids {
        // SAFETY: opens a thread of our own process.
        let thread = unsafe {
            OpenThread(
                THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION,
                0,
                id,
            )
        };
        if thread.is_null() {
            continue;
        }
        let (frames, (priority, base)) = frames_of(thread);
        eprintln!(
            "  thread {id} \"{}\" start {} priority {priority} (base {base})",
            name_of(thread),
            locate(start_of(thread))
        );
        for (i, pc) in frames.into_iter().enumerate() {
            eprintln!("    #{i:<2} {}", locate(pc as usize));
        }
        // SAFETY: we opened it.
        unsafe { CloseHandle(thread) };
    }
}

/// The thread's frames and its current and base scheduling priority (0-31).
fn frames_of(thread: HANDLE) -> (Vec<u64>, (i32, i32)) {
    let mut frames = Vec::with_capacity(MAX_FRAMES);
    let mut info: BasicInfo = BasicInfo {
        exit_status: 0,
        teb: std::ptr::null(),
        client_id: [0; 2],
        affinity: 0,
        priority: 0,
        base_priority: 0,
    };
    // SAFETY: writes `info`, whose layout and size are the system's.
    let status = unsafe {
        NtQueryInformationThread(
            thread,
            ThreadBasicInformation,
            (&raw mut info).cast(),
            size_of::<BasicInfo>() as u32,
            std::ptr::null_mut(),
        )
    };
    if status != 0 || info.teb.is_null() {
        return (frames, (0, 0));
    }
    // SAFETY: zeroed is a valid CONTEXT.
    let mut context = Aligned(unsafe { std::mem::zeroed() });
    context.0.ContextFlags = CONTEXT_FULL_AMD64;
    thread_local! {
        /// Made before any thread stops: one may hold the heap's lock.
        static COPY: std::cell::RefCell<Vec<u8>> = std::cell::RefCell::new(vec![0; SNAPSHOT]);
    }
    COPY.with_borrow_mut(|copy| {
        // SAFETY: suspends a thread that is not this one.
        if unsafe { SuspendThread(thread) } == u32::MAX {
            return;
        }
        // Between suspend and resume nothing allocates or takes a lock, and
        // memory of the thread's is only read by `peek`: a thread that is
        // ending may have lost its TEB and stack.
        let mut copied = 0;
        // SAFETY: writes the stopped thread's registers to `context`.
        let stopped = unsafe { GetThreadContext(thread, &mut context.0) } != 0;
        if stopped {
            // The TEB's NT_TIB holds the stack's base at +8 and its limit at
            // +0x10 (read now: a fiber switch changes them).
            let mut bounds = [0u8; 16];
            if peek(info.teb as usize + 8, &mut bounds) == 16 {
                let bound = |i: usize| bounds[i..i + 8].iter().rev().fold(0usize, |n, b| n << 8 | usize::from(*b));
                let (high, low, rsp) = (bound(0), bound(8), context.0.Rsp as usize);
                if (low..high).contains(&rsp) {
                    copied = peek(rsp, &mut copy[..(high - rsp).min(SNAPSHOT)]);
                }
            }
        }
        // SAFETY: we suspended it.
        unsafe { ResumeThread(thread) };
        if stopped {
            let stack = Stack { at: context.0.Rsp as usize, bytes: &copy[..copied] };
            unwind_by(&images(), context.0, &stack, &mut frames);
        }
    });
    (frames, (info.priority, info.base_priority))
}
fn start_of(thread: HANDLE) -> usize {
    let mut start = 0usize;
    // SAFETY: writes one pointer-sized start address.
    unsafe {
        NtQueryInformationThread(
            thread,
            ThreadQuerySetWin32StartAddress,
            (&raw mut start).cast(),
            size_of::<usize>() as u32,
            std::ptr::null_mut(),
        )
    };
    start
}

fn name_of(thread: HANDLE) -> String {
    let mut name = std::ptr::null_mut();
    // SAFETY: the system allocates the string; we free it with LocalFree.
    unsafe {
        if GetThreadDescription(thread, &mut name) < 0 || name.is_null() {
            return String::new();
        }
        let len = (0..).take_while(|&i| *name.add(i) != 0).count();
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(name, len));
        LocalFree(name.cast::<c_void>());
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureContext;

    /// Work of many shapes: recursion, the heap, formatting, sorting, locks.
    #[inline(never)]
    fn work(depth: usize, seed: u64) -> u64 {
        let mut words: Vec<u64> = (0..24).map(|i| (i ^ seed).wrapping_mul(0x9E37_79B9_7F4A_7C15)).collect();
        words.sort_unstable();
        let text = format!("{:?} {}", &words[..4], f64::from(depth as u32).sin());
        if depth == 0 { text.len() as u64 } else { work(depth - 1, words[3]) ^ text.len() as u64 }
    }

    /// Our walk and the system's agree on this thread's own stack.
    #[test]
    fn walks_as_the_system_does() {
        #[inline(never)]
        fn at_depth(n: usize) -> usize {
            if n > 0 {
                return std::hint::black_box(at_depth(n - 1)) + 1;
            }
            // SAFETY: zeroed is a valid CONTEXT, then filled in.
            let mut context = Aligned(unsafe { std::mem::zeroed() });
            // SAFETY: as above.
            unsafe { RtlCaptureContext(&mut context.0) };
            let system = crate::crash::unwind(context.0);
            let mut copy = vec![0u8; SNAPSHOT];
            let copied = peek(context.0.Rsp as usize, &mut copy);
            let mut ours = Vec::with_capacity(MAX_FRAMES);
            let stack = Stack { at: context.0.Rsp as usize, bytes: &copy[..copied] };
            unwind_by(&images(), context.0, &stack, &mut ours);
            assert!(ours.len() > 12, "{} frames", ours.len());
            assert_eq!(ours, system);
            0
        }
        at_depth(9);
    }

    /// Threads stopped anywhere, DLLs coming and going: no fault, and nearly
    /// every walk ends where threads start.
    #[test]
    fn samples_running_threads() {
        static STOP: AtomicBool = AtomicBool::new(false);
        let (send, ids) = std::sync::mpsc::channel();
        let mut threads: Vec<_> = (0..4)
            .map(|n| {
                let send = send.clone();
                std::thread::spawn(move || {
                    // SAFETY: a plain query.
                    send.send(unsafe { GetCurrentThreadId() }).unwrap();
                    let mut x = n;
                    while !STOP.load(Ordering::Relaxed) {
                        x ^= work(6, x);
                    }
                    std::hint::black_box(x);
                })
            })
            .collect();
        threads.push(std::thread::spawn(|| {
            use windows_sys::Win32::Foundation::FreeLibrary;
            use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;
            let name: Vec<u16> = "winmm.dll\0".encode_utf16().collect();
            while !STOP.load(Ordering::Relaxed) {
                // SAFETY: loads and lets go of a system library.
                unsafe {
                    let library = LoadLibraryW(name.as_ptr());
                    if !library.is_null() {
                        FreeLibrary(library);
                    }
                }
                // Threads that end while they are sampled.
                let _ = std::thread::spawn(|| std::hint::black_box(work(1, 7))).join();
            }
        }));
        let ids: Vec<u32> = (0..4).map(|_| ids.recv().unwrap()).collect();
        let ntdll = {
            use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
            let name: Vec<u16> = "ntdll.dll\0".encode_utf16().collect();
            // SAFETY: looks up a library loaded for the process's life.
            let base = unsafe { GetModuleHandleW(name.as_ptr()) } as usize;
            base..images().image_of(base).expect("ntdll is listed").end
        };
        let (mut whole, mut all, mut took) = (0, 0, std::time::Duration::ZERO);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while std::time::Instant::now() < until {
            for _ in 0..100 {
                for id in &ids {
                    let from = std::time::Instant::now();
                    let (_, frames) = sample_thread(*id).expect("a running thread");
                    took += from.elapsed();
                    all += 1;
                    whole += usize::from(frames.len() > 3 && frames.last().is_some_and(|pc| ntdll.contains(&(*pc as usize))));
                }
            }
            for id in thread_ids() {
                sample_thread(id);
            }
        }
        STOP.store(true, Ordering::Relaxed);
        for thread in threads {
            thread.join().unwrap();
        }
        eprintln!("{whole} of {all} walks whole, {:?} each", took / all as u32);
        assert!(all > 1000 && whole * 100 >= all * 97, "{whole} of {all} walks whole");
    }

    /// Frames that make no sense end the walk; they never fault.
    #[test]
    fn survives_nonsense() {
        let images = images();
        let mut seed = 0x1234_5678_9ABC_DEF1u64;
        let mut random = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let at = 0x10_0000usize;
        let mut bytes = vec![0u8; 4096];
        for _ in 0..200_000 {
            // Words that are code addresses, stack addresses or noise.
            let mut word = |what: u64| match what % 4 {
                0 | 1 => {
                    let image = &images.0[random() as usize % images.0.len()];
                    if image.count == 0 {
                        return random();
                    }
                    // SAFETY: an entry of a listed image's table.
                    let entry = unsafe { *image.table.add(random() as usize % image.count) };
                    (image.base + entry.begin as usize) as u64 + random() % u64::from((entry.end - entry.begin).max(1))
                }
                2 => at as u64 + random() % 5000,
                _ => random(),
            };
            let place = word(3) as usize % 500 * 8;
            let value = word(place as u64 / 8);
            bytes[place..place + 8].copy_from_slice(&value.to_le_bytes());
            // SAFETY: zeroed is a valid CONTEXT.
            let mut context: CONTEXT = unsafe { std::mem::zeroed() };
            for n in 0..16 {
                *crate::crash::gpr(&mut context, n) = word(u64::from(n));
            }
            context.Rip = word(0);
            context.Rsp = at as u64 + word(3) % 4096;
            let mut frames = Vec::with_capacity(MAX_FRAMES);
            unwind_by(&images, context, &Stack { at, bytes: &bytes }, &mut frames);
            assert!(!frames.is_empty() && frames.len() <= MAX_FRAMES);
        }
    }
}