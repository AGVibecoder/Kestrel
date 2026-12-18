//! Pre-submit upload batching for the fed graphics heap (#16): collapses
//! overlapping and adjacent upload slices into minimal non-overlapping copies,
//! verifies the result with an independent byte-interval replay validator, and
//! falls back automatically to the original submission if validation fails.
//!
//! Controlled by `LARP_HEAP_PLAN`:
//! - unset / `1` / `on` / `apply`: active pre-submit batching with validated fallback
//! - `report`: log plan savings without modifying the submitted copies
//! - `0` / `off`: disabled
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use windows::core::Interface;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Write {
    /// Index into the source-table (identifies upload buffer + arena owner).
    src: usize,
    offset: u64,
    at: u64,
    len: u64,
}

impl Write {
    fn end(self) -> u64 {
        self.at + self.len
    }
    fn slice(self, at: u64, end: u64) -> Self {
        Self {
            offset: self.offset + (at - self.at),
            at,
            len: end - at,
            ..self
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Off,
    Report,
    Apply,
}

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| match std::env::var("LARP_HEAP_PLAN").map(|v| v.trim().to_ascii_lowercase()) {
        Ok(v) if matches!(v.as_str(), "0" | "off" | "false" | "no") => Mode::Off,
        Ok(v) if v == "report" => Mode::Report,
        _ => Mode::Apply,
    })
}

/// Counts: `[applied_batches, copies_saved, bytes_saved, fallbacks]`.
static STATS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

// Sweep half-open intervals. Sequence index breaks ties in favour of the last writer.
fn plan(input: &[Write]) -> Option<Vec<Write>> {
    let mut edges = Vec::with_capacity(input.len() * 2);
    for (i, w) in input.iter().enumerate() {
        if w.len == 0 {
            continue;
        }
        w.offset.checked_add(w.len)?;
        edges.push((w.at, true, i));
        edges.push((w.at.checked_add(w.len)?, false, i));
    }
    edges.sort_unstable();
    let mut out: Vec<Write> = Vec::new();
    let mut active = BTreeSet::<usize>::new();
    let mut prev = 0;
    for (at, start, i) in edges {
        if prev < at
            && let Some(&last) = active.last()
        {
            let w = input[last].slice(prev, at);
            if let Some(tail) = out.last_mut()
                && tail.src == w.src
                && tail.end() == w.at
                && tail.offset + tail.len == w.offset
            {
                tail.len += w.len;
            } else {
                out.push(w);
            }
        }
        if start {
            active.insert(i);
        } else {
            active.remove(&i);
        }
        prev = at;
    }
    Some(out)
}

// Independent forward replay. Split overwritten spans at both edges and
// compare every surviving byte range, including gaps and merged boundaries.
fn valid(input: &[Write], output: &[Write]) -> bool {
    let mut map = BTreeMap::<u64, Write>::new();
    for &w in input {
        if w.len == 0 {
            continue;
        }
        if w.at.checked_add(w.len).is_none() || w.offset.checked_add(w.len).is_none() {
            return false;
        }
        while let Some((&k, &old)) = map.range(..w.end()).next_back() {
            if old.end() <= w.at {
                break;
            }
            map.remove(&k);
            if old.at < w.at {
                map.insert(k, old.slice(old.at, w.at));
            }
            if old.end() > w.end() {
                map.insert(w.end(), old.slice(w.end(), old.end()));
            }
        }
        map.insert(w.at, w);
    }
    let mut expected = map.into_values();
    let mut current = expected.next();
    for &w in output {
        if w.len == 0 || w.at.checked_add(w.len).is_none() || w.offset.checked_add(w.len).is_none()
        {
            return false;
        }
        let mut at = w.at;
        while at < w.end() {
            let Some(old) = current else { return false };
            if old.at != at || old.src != w.src || old.offset != w.offset + (at - w.at) {
                return false;
            }
            at = old.end().min(w.end());
            current = if at < old.end() {
                Some(old.slice(at, old.end()))
            } else {
                expected.next()
            };
        }
    }
    current.is_none()
}

/// Only replace the batch when planning strictly lowers copy count or lowers
/// total copied bytes without inflating copy count (e.g., splitting a large
/// base write around a tiny interior patch is avoided).
fn worthwhile(input: &[Write], output: &[Write]) -> bool {
    if output.len() < input.len() {
        return true;
    }
    if output.len() == input.len() {
        let in_bytes: u64 = input.iter().map(|w| w.len).sum();
        let out_bytes: u64 = output.iter().map(|w| w.len).sum();
        return out_bytes < in_bytes;
    }
    false
}

/// Cheap pre-check: returns `true` only if `slices` (`(at, len, src_raw, offset)`)
/// contains at least one overlapping range, an arithmetic overflow, a zero-length
/// slice, or two adjacent slices from the same buffer whose source offsets also
/// touch. When `false`, every slice is already pairwise disjoint and non-mergeable,
/// so the full `BTreeSet` sweep + `BTreeMap` replay validator can be skipped at
/// near-zero CPU cost on the hot submit thread.
fn needs_plan(slices: &[(u64, u64, usize, u64)]) -> bool {
    if slices.len() < 2 {
        return false;
    }
    // Fast O(N) check when slices are already sorted by destination offset `at`
    // (the common case after `opt_heap_coalesce` / `COALESCE_STAGING`).
    let mut sorted = true;
    let mut prev_end = 0u64;
    let mut prev_src = 0usize;
    let mut prev_src_end = 0u64;
    for (idx, &(at, len, src, off)) in slices.iter().enumerate() {
        let Some(end) = at.checked_add(len) else {
            return true;
        };
        let Some(src_end) = off.checked_add(len) else {
            return true;
        };
        if len == 0 {
            return true;
        }
        if idx > 0 {
            if at < prev_end {
                if at < slices[idx - 1].0 {
                    sorted = false;
                    break;
                }
                return true;
            }
            if at == prev_end && src == prev_src && off == prev_src_end {
                return true;
            }
        }
        prev_end = end;
        prev_src = src;
        prev_src_end = src_end;
    }
    if sorted {
        return false;
    }
    // Out-of-order: sort lightweight tuples by `at` and check adjacent pairs.
    let mut order: Vec<(u64, u64, usize, u64)> = slices.to_vec();
    order.sort_unstable_by_key(|s| s.0);
    for pair in order.windows(2) {
        let (a0, l0, s0, o0) = pair[0];
        let (a1, l1, s1, o1) = pair[1];
        let Some(e0) = a0.checked_add(l0) else { return true };
        let Some(so0) = o0.checked_add(l0) else { return true };
        if l0 == 0 || l1 == 0 || a1.checked_add(l1).is_none() || o1.checked_add(l1).is_none() {
            return true;
        }
        if a1 < e0 || (a1 == e0 && s0 == s1 && o1 == so0) {
            return true;
        }
    }
    false
}

/// Runs the validated upload planner on `queued`. In `Apply` mode (default),
/// replaces `queued` with the verified coalesced slices when beneficial, or
/// leaves `queued` untouched as a safe pre-submit fallback if planning or
/// validation fails. All arena pieces were already marked `taken` for `number`
/// during `drain()`; any dedicated (`arena: None`) buffer whose bytes are
/// completely superseded is dropped here because it is never submitted to the
/// GPU.
pub(super) fn apply(number: u64, queued: &mut Vec<super::Queued>) {
    let mode = mode();
    if mode == Mode::Off || queued.len() < 2 {
        return;
    }
    // Zero-allocation fast path when already sorted and pairwise disjoint.
    if mode == Mode::Apply {
        let mut quick_sorted_disjoint = true;
        let mut prev_at = 0u64;
        let mut prev_end = 0u64;
        let mut prev_raw = 0usize;
        let mut prev_src_end = 0u64;
        for (idx, q) in queued.iter().enumerate() {
            let raw = q.buffer.as_raw() as usize;
            let (Some(end), Some(src_end)) = (q.at.checked_add(q.len), q.offset.checked_add(q.len)) else {
                quick_sorted_disjoint = false;
                break;
            };
            if q.len == 0 {
                quick_sorted_disjoint = false;
                break;
            }
            if idx > 0
                && (q.at < prev_at
                    || q.at < prev_end
                    || (q.at == prev_end && raw == prev_raw && q.offset == prev_src_end))
            {
                quick_sorted_disjoint = false;
                break;
            }
            prev_at = q.at;
            prev_end = end;
            prev_raw = raw;
            prev_src_end = src_end;
        }
        if quick_sorted_disjoint {
            return;
        }
        // Out-of-order check without allocating BTreeSet/BTreeMap unless an overlap/merge exists.
        let mut slices: Vec<(u64, u64, usize, u64)> = queued
            .iter()
            .map(|q| (q.at, q.len, q.buffer.as_raw() as usize, q.offset))
            .collect();
        if !needs_plan(&slices) {
            slices.clear();
            return;
        }
    }
    let start = std::time::Instant::now();
    // Deduplicate source buffers by raw COM pointer so adjacent slices from the
    // same upload arena/buffer share one `src` id and can coalesce cleanly.
    let mut src_ids: Vec<(usize, usize)> = Vec::with_capacity(8);
    let mut input = Vec::with_capacity(queued.len());
    for (idx, q) in queued.iter().enumerate() {
        let raw = q.buffer.as_raw() as usize;
        let src = match src_ids.iter().position(|&(r, _)| r == raw) {
            Some(s) => s,
            None => {
                let s = src_ids.len();
                src_ids.push((raw, idx));
                s
            }
        };
        input.push(Write {
            src,
            offset: q.offset,
            at: q.at,
            len: q.len,
        });
    }
    let Some(out) = plan(&input) else {
        STATS[3].fetch_add(1, Ordering::Relaxed);
        tracing::warn!(
            number,
            original = queued.len(),
            "upload plan overflowed, falling back to original submission"
        );
        return;
    };
    if mode == Mode::Report {
        if !valid(&input, &out) {
            STATS[3].fetch_add(1, Ordering::Relaxed);
            tracing::warn!(
                number,
                original = queued.len(),
                "upload plan rejected by validator, retaining original submission"
            );
            return;
        }
        tracing::info!(
            number,
            original = queued.len(),
            planned = out.len(),
            planning_us = start.elapsed().as_micros() as u64,
            "upload plan report only"
        );
        return;
    }
    if !worthwhile(&input, &out) {
        return;
    }
    if !valid(&input, &out) {
        STATS[3].fetch_add(1, Ordering::Relaxed);
        tracing::warn!(
            number,
            original = queued.len(),
            "upload plan rejected by validator, falling back to original submission"
        );
        return;
    }
    let in_bytes: u64 = input.iter().map(|w| w.len).sum();
    let out_bytes: u64 = out.iter().map(|w| w.len).sum();
    let copies_saved = queued.len().saturating_sub(out.len()) as u64;
    let bytes_saved = in_bytes.saturating_sub(out_bytes);
    let rebuilt: Vec<super::Queued> = out
        .into_iter()
        .map(|w| {
            let template = &queued[src_ids[w.src].1];
            super::Queued {
                buffer: template.buffer.clone(),
                offset: w.offset,
                arena: template.arena,
                at: w.at,
                len: w.len,
            }
        })
        .collect();
    *queued = rebuilt;
    STATS[0].fetch_add(1, Ordering::Relaxed);
    STATS[1].fetch_add(copies_saved, Ordering::Relaxed);
    STATS[2].fetch_add(bytes_saved, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn w(src: usize, offset: u64, at: u64, len: u64) -> Write {
        Write {
            src,
            offset,
            at,
            len,
        }
    }
    #[test]
    fn splits_gaps_sources_and_rejects_bad_offsets() {
        let input = [
            w(1, 0, 0, 8),
            w(2, 7, 2, 2),
            w(1, 8, 8, 1),
            w(1, 9, 10, 1),
            w(1, 0, 4, 0),
        ];
        let mut out = plan(&input).unwrap();
        assert_eq!(
            out,
            [w(1, 0, 0, 2), w(2, 7, 2, 2), w(1, 4, 4, 5), w(1, 9, 10, 1)]
        );
        assert!(valid(&input, &out));
        out[2].offset += 1;
        assert!(!valid(&input, &out));
        assert!(!valid(&input, &out[..2]));
        assert!(plan(&[w(1, u64::MAX, 0, 1)]).is_none());
        assert!(plan(&[w(1, 0, u64::MAX, 1)]).is_none());
    }
    #[test]
    fn worthwhile_avoids_inflating_copy_count_on_interior_hole() {
        // Interior hole turns 2 copies into 3: keep original 2 copies.
        let hole = [w(0, 0, 0, 100), w(1, 0, 40, 10)];
        let hole_plan = plan(&hole).unwrap();
        assert_eq!(hole_plan.len(), 3);
        assert!(valid(&hole, &hole_plan));
        assert!(!worthwhile(&hole, &hole_plan));

        // Full overwrite collapses 2 copies into 1: apply!
        let overwrite = [w(0, 0, 0, 100), w(1, 0, 0, 100)];
        let overwrite_plan = plan(&overwrite).unwrap();
        assert_eq!(overwrite_plan.len(), 1);
        assert!(valid(&overwrite, &overwrite_plan));
        assert!(worthwhile(&overwrite, &overwrite_plan));

        // Partial tail overwrite keeps 2 copies but trims redundant bytes: apply!
        let tail = [w(0, 0, 0, 100), w(1, 0, 50, 50)];
        let tail_plan = plan(&tail).unwrap();
        assert_eq!(tail_plan.len(), 2);
        assert!(valid(&tail, &tail_plan));
        assert!(worthwhile(&tail, &tail_plan));
    }
    #[test]
    fn fast_disjoint_check_skips_non_overlapping_batches() {
        // Sorted disjoint (different buffers or non-touching offsets): skip!
        assert!(!needs_plan(&[(0, 16, 1, 0), (32, 16, 1, 16), (48, 16, 2, 0)]));
        // Unsorted disjoint: skip!
        assert!(!needs_plan(&[(64, 16, 1, 0), (0, 16, 1, 0), (32, 16, 2, 0)]));
        // Touching same-buffer contiguous offset: needs plan!
        assert!(needs_plan(&[(0, 16, 1, 0), (16, 16, 1, 16)]));
        // Overlapping ranges (unsorted): needs plan!
        assert!(needs_plan(&[(32, 16, 1, 0), (0, 40, 2, 0)]));
    }
    #[test]
    fn compare_to_byte_replay() {
        let mut seed = 41u32;
        let mut rand = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 16) as u64
        };
        for _ in 0..1000 {
            let input: Vec<_> = (0..32)
                .map(|_| w(rand() as usize % 3, rand() % 64, rand() % 64, rand() % 32))
                .collect();
            let out = plan(&input).unwrap();
            assert!(valid(&input, &out));
            let replay = |writes: &[Write]| {
                let mut bytes = [None; 96];
                for w in writes {
                    for i in 0..w.len {
                        bytes[(w.at + i) as usize] = Some((w.src, w.offset + i));
                    }
                }
                bytes
            };
            assert_eq!(replay(&input), replay(&out));
        }
    }
}
