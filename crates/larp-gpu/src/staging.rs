//! Upload memory for bytes the CPU sends to buffers in the card's memory.
//! A user cuts a piece of `n` bytes, writes the bytes into it, and queues a
//! copy out of it; the submission that takes the copy marks the piece taken
//! by its number. Pieces are cut from arenas of [`ARENA`] bytes, and an arena
//! is cut from again once nothing waits in it and the highest submission
//! that took a piece of it has finished. A piece of more than
//! [`ARENA_PIECE_MOST`] bytes is an upload buffer of its own, which the
//! caller retires once its copy is on a queue.
//!
//! Each user keeps its own [`Staging`] behind its own lock (the buffer
//! objects' uploads, `crate::shadow`; the fed heap, `crate::heapfeed`): the
//! arenas are written only under it.
//!
//! The lock protects the arenas; the host's call that makes upload memory is
//! made with no lock held, since the submitting thread waits for the users'
//! locks. So [`Staging::cut`] never makes memory: where no arena has room
//! and none is free, or the piece is a buffer of its own, it says what is
//! wanted ([`Want`]). The user lets its lock go, has it made
//! ([`Want::make`]), takes the lock again and cuts the piece from what was
//! made ([`Staging::cut_with`]). Arenas are only ever added: one made by a
//! thread that another thread's arena overtook meanwhile is a spare.
//!
//! What the users keep for it: a piece's bytes are read and its copy queued
//! in one section of the user's lock, the cut included, so that a later
//! copy holds later bytes whichever threads make them.

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use crate::host::host;

/// Bytes of an upload arena (4 MiB when GPU_UPLOAD VRAM is active so all
/// 8 shards fit comfortably inside L3/Infinity Cache; 16 MiB otherwise).
pub(crate) static DIRECT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn arena_bytes() -> u64 {
    if crate::perf_flags::opt_gpu_upload_staging() { 4 << 20 } else { 16 << 20 }
}
/// An upload of more than this gets a buffer of its own.
const ARENA_PIECE_MOST: u64 = 2 << 20;

/// Upload memory cut for one upload: the CPU writes the piece, and the
/// copy of the submission that takes it reads it.
pub(crate) struct Piece {
    pub(crate) buffer: ID3D12Resource,
    /// Where the piece begins in `buffer`.
    pub(crate) offset: u64,
    /// Where the CPU writes it (`buffer`'s mapping at `offset`).
    pub(crate) data: *mut u8,
    /// The arena it was cut from; none for a buffer of its own.
    pub(crate) arena: Option<usize>,
}

/// One arena of upload memory.
struct Arena {
    buffer: ID3D12Resource,
    data: *mut u8,
    /// Bytes cut since it was last (re)started.
    used: u64,
    /// Pieces cut and not yet taken by a submission.
    waiting: u32,
    /// The highest submission that took a piece of it: it is used again
    /// once that one has finished and nothing waits in it.
    sent_in: u64,
}

/// A user's arenas.
pub(crate) struct Staging {
    arenas: Vec<Arena>,
    /// The arena pieces are cut from now.
    current: Option<usize>,
    /// The name its arenas are given on the host.
    name: &'static str,
    /// Told of every upload buffer made: whether an arena, and its bytes.
    made: fn(bool, u64),
}

// SAFETY: the arenas' mappings are written only by the holder of the
// `Staging` (each user keeps it behind its own lock); D3D12 objects are
// free-threaded.
unsafe impl Send for Staging {}

impl Staging {
    /// No arenas yet. `name`: what its arenas are called on the host;
    /// `made`: told of each upload buffer made (whether an arena, bytes).
    pub(crate) const fn new(name: &'static str, made: fn(bool, u64)) -> Staging {
        Staging { arenas: Vec::new(), current: None, name, made }
    }

    /// Upload memory for `len` bytes: from an arena, or a buffer of its own
    /// over [`ARENA_PIECE_MOST`]. Makes nothing: where that takes upload
    /// memory not yet made, what is wanted, which the caller makes with its
    /// lock let go and cuts from with [`Staging::cut_with`].
    pub(crate) fn cut(&mut self, len: u64) -> Result<Piece, Want> {
        let (name, made) = (self.name, self.made);
        let want = |own| Want { len, own, name, made };
        if len > ARENA_PIECE_MOST {
            return Err(want(true));
        }
        let piece = len.max(1).next_multiple_of(16);
        if self.current.is_none_or(|i| self.arenas[i].used + piece > arena_bytes()) {
            let finished = crate::host::finished();
            let current = self.current;
            let free = self
                .arenas
                .iter()
                .enumerate()
                .position(|(i, a)| reusable(i, current, a.waiting == 0, a.sent_in, finished));
            let Some(i) = free else {
                return Err(want(false));
            };
            self.arenas[i].used = 0;
            self.current = Some(i);
        }
        Ok(self.cut_current(piece))
    }

    /// Upload memory for `len` bytes from `made` (a [`Want`]'s, made with
    /// no lock held): a buffer of its own is the piece; an arena is added
    /// to the arenas, becomes the current one if that has no room for the
    /// piece, and the piece is cut from the current one. `Err(made)`, with
    /// nothing changed, where `made` cannot hold the piece (an arena for a
    /// piece over [`ARENA_PIECE_MOST`], a buffer of its own shorter than
    /// `len`): never for the `len` of the [`Want`] it was made for. The
    /// caller drops it with its lock let go.
    pub(crate) fn cut_with(&mut self, len: u64, mut made: Made) -> Result<Piece, Made> {
        if made.own {
            if made.len < len {
                return Err(made);
            }
            let buffer = made.buffer.take().expect("live Made holds a buffer");
            return Ok(Piece { buffer, offset: 0, data: made.data, arena: None });
        }
        if len > ARENA_PIECE_MOST {
            return Err(made);
        }
        let buffer = made.buffer.take().expect("live Made holds a buffer");
        self.arenas.push(Arena { buffer, data: made.data, used: 0, waiting: 0, sent_in: 0 });
        let piece = len.max(1).next_multiple_of(16);
        if self.current.is_none_or(|i| self.arenas[i].used + piece > arena_bytes()) {
            self.current = Some(self.arenas.len() - 1);
        }
        Ok(self.cut_current(piece))
    }

    /// [`Staging::cut_with`] of `made` where there is some and it holds the
    /// piece, else [`Staging::cut`]. What of `made` is not used stays in it,
    /// for the caller to drop with its lock let go.
    pub(crate) fn cut_from(&mut self, len: u64, made: &mut Option<Made>) -> Result<Piece, Want> {
        // Another producer may have filled the same shortage while the
        // lock was released. Recheck before retaining a duplicate arena.
        // Leave the unused allocation with the caller for reuse or drop
        // outside this lock. Dedicated pieces keep their original path.
        if made.as_ref().is_some_and(|m| !m.own)
            && let Ok(piece) = self.cut(len)
        {
            return Ok(piece);
        }
        match made.take().map(|m| self.cut_with(len, m)) {
            Some(Ok(piece)) => Ok(piece),
            Some(Err(m)) => {
                *made = Some(m);
                self.cut(len)
            }
            None => self.cut(len),
        }
    }

    /// A piece of `piece` bytes (on 16) from the current arena, which has
    /// room for it.
    fn cut_current(&mut self, piece: u64) -> Piece {
        let i = self.current.expect("an arena with room is current");
        let a = &mut self.arenas[i];
        let at = a.used;
        a.used += piece;
        a.waiting += 1;
        // SAFETY: inside the arena's mapping (`ARENA` bytes).
        Piece { buffer: a.buffer.clone(), offset: at, data: unsafe { a.data.add(at as usize) }, arena: Some(i) }
    }

    /// A piece cut from arena `arena` (a [`Piece`]'s) is taken by
    /// submission `number`: the arena is used again once that one has
    /// finished. Nothing for a buffer of its own.
    pub(crate) fn taken(&mut self, arena: Option<usize>, number: u64) {
        if let Some(i) = arena {
            let a = &mut self.arenas[i];
            a.waiting = a.waiting.saturating_sub(1);
            a.sent_in = a.sent_in.max(number);
        }
    }

    /// Atlas Package v2.2 (GPL-3.0-or-later), Loom C49
    /// (`LARP_DMA_COPY_COALESCE`): the last piece cut, `[prev_offset,
    /// prev_offset + prev_len)` of arena `arena`, at the tip of the current
    /// arena, grown in place by `add_len` bytes: where the CPU writes them
    /// (`prev_offset + prev_len`). No new piece (`waiting` stays); the next
    /// cut stays on 16. `None` where it is not the tip, or would pass
    /// [`ARENA_PIECE_MOST`] or the arena.
    pub(crate) fn try_extend_last(&mut self, arena: usize, prev_offset: u64, prev_len: u64, add_len: u64) -> Option<*mut u8> {
        if self.current != Some(arena) || prev_len == 0 || add_len == 0 {
            return None;
        }
        let total_len = prev_len.checked_add(add_len)?;
        if total_len > ARENA_PIECE_MOST {
            return None;
        }
        let a = self.arenas.get_mut(arena)?;
        let expected_used = prev_offset.checked_add(prev_len.max(1).next_multiple_of(16))?;
        if a.used != expected_used {
            return None;
        }
        let old_end = prev_offset.checked_add(prev_len)?;
        let new_end = old_end.checked_add(add_len)?;
        let new_used = new_end.next_multiple_of(16);
        if new_used > arena_bytes() {
            return None;
        }
        a.used = new_used;
        // SAFETY: `[old_end, new_end)` is inside the arena's mapping
        // (`arena_bytes()` bytes).
        Some(unsafe { a.data.add(old_end as usize) })
    }

    /// Atlas Package v2.2 (GPL-3.0-or-later), Loom C49: where the CPU
    /// writes piece `[offset, offset + len)` of arena `arena`, one not yet
    /// taken by a submission, for bytes of the same range written again in
    /// place (no second piece, no second copy).
    pub(crate) fn try_reuse_exact(&self, arena: usize, offset: u64, len: u64) -> Option<*mut u8> {
        let a = self.arenas.get(arena)?;
        if offset.checked_add(len)? > arena_bytes() {
            return None;
        }
        // SAFETY: `[offset, offset + len)` is inside the arena's mapping.
        Some(unsafe { a.data.add(offset as usize) })
    }
}

/// Upload memory a [`Staging::cut`] wants made: an arena, or a buffer of
/// its own of `len` bytes.
pub(crate) struct Want {
    len: u64,
    own: bool,
    name: &'static str,
    made: fn(bool, u64),
}

/// Maximum unused full arenas cached for instant zero-allocation reuse (#18)
/// when competing producers drop a surplus `Made` arena after `cut_from`.
const MAX_SPARE_ARENAS: usize = 2;

struct SpareArena {
    buffer: ID3D12Resource,
    data: *mut u8,
    len: u64,
}

// SAFETY: `ID3D12Resource` is free-threaded and `data` is the persistent CPU
// mapping of an idle, unreferenced upload arena.
unsafe impl Send for SpareArena {}

static SPARE_ARENAS: std::sync::Mutex<Vec<SpareArena>> = std::sync::Mutex::new(Vec::new());

fn take_spare_arena(bytes: u64) -> Option<(ID3D12Resource, *mut u8)> {
    let mut spares = SPARE_ARENAS.lock().unwrap_or_else(|e| e.into_inner());
    let pos = spares.iter().rposition(|s| s.len == bytes)?;
    let spare = spares.swap_remove(pos);
    Some((spare.buffer, spare.data))
}

fn return_spare_arena(buffer: ID3D12Resource, data: *mut u8, len: u64) {
    if len != arena_bytes() {
        return;
    }
    let mut spares = SPARE_ARENAS.lock().unwrap_or_else(|e| e.into_inner());
    if spares.len() < MAX_SPARE_ARENAS {
        spares.push(SpareArena { buffer, data, len });
    }
}

impl Want {
    /// Makes it on the host, with no lock of the user's held (the host's
    /// call may wait). `None` if the host made no upload buffer.
    pub(crate) fn make(self) -> Option<Made> {
        let bytes = if self.own { self.len } else { arena_bytes() };
        if !self.own
            && let Some((buffer, data)) = take_spare_arena(bytes)
        {
            return Some(Made { buffer: Some(buffer), data, own: false, len: bytes });
        }
        let host = host()?;
        let pooled = crate::xtx::enabled(host);
        let has_vram_headroom = crate::cardmem::figures().is_some_and(|f| f.budget >= (12 << 30))
            && crate::cardmem::may_place(bytes);
        let direct = !pooled
            && !self.own
            && has_vram_headroom
            && (crate::perf_flags::opt_gpu_upload_staging() || crate::perf_flags::gpu_memory());
        let (buffer, data) = if pooled {
            crate::xtx::map(host, crate::hostmem::Pool::Upload, bytes)
                .inspect(|_| { DIRECT.fetch_add(bytes, std::sync::atomic::Ordering::Relaxed); })
                .or_else(|| host.system_upload_buffer(crate::hostmem::Pool::Upload, bytes))?
        } else if direct {
            host.card_mapped_buffer(crate::hostmem::Pool::Upload, bytes)
                .inspect(|_| { DIRECT.fetch_add(bytes, std::sync::atomic::Ordering::Relaxed); })
                .or_else(|| host.upload_buffer(crate::hostmem::Pool::Upload, bytes))?
        } else {
            host.upload_buffer(crate::hostmem::Pool::Upload, bytes)?
        };
        if !self.own {
            let name = self.name;
            crate::host::name(&buffer, || name.into());
        }
        (self.made)(!self.own, bytes);
        Some(Made { buffer: Some(buffer), data, own: self.own, len: bytes })
    }
}

/// Upload memory made for a [`Want`], for [`Staging::cut_with`].
/// If an unused arena (`!own`) is dropped without being consumed by `cut_with`,
/// it is recycled into [`SPARE_ARENAS`] up to [`MAX_SPARE_ARENAS`] instead of
/// immediately freeing and re-allocating on the graphics kernel.
pub(crate) struct Made {
    buffer: Option<ID3D12Resource>,
    data: *mut u8,
    own: bool,
    len: u64,
}

impl Drop for Made {
    fn drop(&mut self) {
        if !self.own
            && let Some(buffer) = self.buffer.take()
        {
            return_spare_arena(buffer, self.data, self.len);
        }
    }
}

fn reusable(i: usize, current: Option<usize>, idle: bool, sent: u64, finished: u64) -> bool {
    Some(i) != current && idle && sent <= finished
}

#[cfg(test)]
mod allocation_trials {
    use super::*;
    use std::time::Instant;

    #[test]
    fn held_until_every_piece_and_fence_is_done() {
        assert!(!reusable(0, Some(0), true, 5, 6));
        assert!(!reusable(0, Some(1), false, 5, 6));
        assert!(!reusable(0, Some(1), true, 6, 5));
        assert!(reusable(0, Some(1), true, 6, 6));
    }

    #[test]
    #[ignore = "requires a D3D12 adapter"]
    fn competing_producers_reuse_the_first_arena() {
        let mut staging = Staging::new("test", |_, _| {});
        let mut first = staging.cut(32).err().unwrap().make();
        let mut second = staging.cut(32).err().unwrap().make();
        assert!(first.is_some() && second.is_some());
        let a = staging.cut_from(32, &mut first).ok().unwrap();
        let b = staging.cut_from(32, &mut second).ok().unwrap();
        assert_eq!(a.arena, b.arena);
        assert!(b.offset >= a.offset + 32);
        assert_eq!(staging.arenas.len(), 1);
        assert!(first.is_none() && second.is_some());
        staging.taken(a.arena, 7);
        staging.taken(b.arena, 5);
        assert_eq!(staging.arenas[0].sent_in, 7);
        assert_eq!(staging.arenas[0].waiting, 0);
        staging.arenas[0].used = arena_bytes();
        let c = staging.cut_from(32, &mut second).ok().unwrap();
        assert_ne!(a.arena, c.arena);
        assert!(second.is_none());
    }

    // Local experiment only. No title data and no submissions.
    #[test]
    #[ignore = "requires a D3D12 adapter"]
    fn allocation_latency() {
        use crate::hostmem::Pool;
        let host = crate::host::host().unwrap();
        for bytes in [65536, 1048576, 16777216] {
            for placed in [false, true] {
                let make = || {
                    if placed {
                        host.uav_buffer_in_heap(Pool::Copies, bytes).map(|(b,h)| (b,Some(h)))
                    } else {
                        host.uav_buffer(Pool::Copies, bytes).map(|b| (b,None))
                    }
                };
                // Hold at most one spare plus a single live request. Compare
                // direct allocation and nonblocking take with direct fallback.
                for ahead in [false, true] {
                    let mut samples = Vec::new();
                    let mut misses = 0;
                    std::thread::scope(|scope| {
                        let (tx, rx) = std::sync::mpsc::sync_channel(1);
                        let (request, work) = std::sync::mpsc::sync_channel(1);
                        if ahead {
                            scope.spawn(move || {
                                while work.recv().is_ok() {
                                    if tx.send(make()).is_err() { break; }
                                }
                            });
                            request.send(()).unwrap();
                        }
                        for _ in 0..64 {
                            let start = Instant::now();
                            let received = rx.try_recv().ok();
                            let refill = received.is_some();
                            let buffer = received.flatten().or_else(|| {
                                misses += 1;
                                make()
                            }).unwrap();
                            samples.push(start.elapsed().as_micros());
                            if refill { let _ = request.try_send(()); }
                            // SAFETY: this live buffer stays owned through the query.
                            assert_ne!(unsafe { buffer.0.GetGPUVirtualAddress() }, 0);
                            drop(buffer);
                            std::thread::sleep(std::time::Duration::from_millis(1));
                        }
                        drop(rx);
                        drop(request);
                    });
                    samples.sort_unstable();
                    eprintln!("bytes={bytes} placed={placed} ahead={ahead} direct={misses} p50_us={} p95_us={} max_us={}", samples[31],samples[60],samples[63]);
                }
            }
        }
    }
}
