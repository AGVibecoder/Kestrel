//! Report-only. The original staging owners and submission order remain untouched.
use std::collections::{BTreeMap, BTreeSet};
use windows::core::Interface;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Write {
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

pub(super) fn observe(number: u64, queued: &[super::Queued]) {
    static REPORT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if queued.len() < 2
        || !*REPORT.get_or_init(|| std::env::var("LARP_HEAP_PLAN").as_deref() == Ok("report"))
    {
        return;
    }
    let start = std::time::Instant::now();
    let input: Vec<_> = queued
        .iter()
        .map(|q| Write {
            src: q.buffer.as_raw() as usize,
            offset: q.offset,
            at: q.at,
            len: q.len,
        })
        .collect();
    let Some(out) = plan(&input).filter(|out| valid(&input, out)) else {
        tracing::warn!(
            number,
            "upload plan rejected, retaining original submission"
        );
        return;
    };
    tracing::info!(
        number,
        original = queued.len(),
        planned = out.len(),
        planning_us = start.elapsed().as_micros() as u64,
        "upload plan report only"
    );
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
