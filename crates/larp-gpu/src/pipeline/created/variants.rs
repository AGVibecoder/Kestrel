//! Replay only validated changes to the game's stream on a matching base.
//! Both keys include the shaders and decoded state. Refuse unknown layouts.
use super::{Listed, Record};

#[derive(Clone, Copy)]
enum Change {
    SingleTarget,
    Blend,
    Cull,
    Color,
}
include!("variant_keys.rs");

pub(in crate::pipeline) fn targets() -> impl Iterator<Item = &'static str> {
    RULES.iter().map(|r| r.1)
}

fn generate(key: &str, get: impl FnOnce() -> Option<Listed>) -> Option<Listed> {
    let i = RULES.binary_search_by_key(&key, |r| r.0).ok()?;
    let (_, expected, change) = RULES[i];
    let mut recipe = get()?;
    let state = recipe.state.as_mut()?;
    let mut patch = |kind, offset: usize, before: u32, after: u32| -> Option<()> {
        let bytes = &mut state.iter_mut().find(|(k, _)| *k == kind)?.1;
        let field = bytes.get_mut(offset..offset + 4)?;
        if field != before.to_le_bytes() {
            return None;
        }
        field.copy_from_slice(&after.to_le_bytes());
        Some(())
    };
    match change {
        Change::SingleTarget => {
            for slot in 1..6 {
                patch(15, slot * 4, if slot == 4 { 34 } else { 28 }, 0)?;
            }
            patch(15, 32, 6, 1)?;
            patch(16, 0, 20, 55)?;
        }
        Change::Blend => {
            for (offset, old, new) in [(4, 0, 1), (16, 5, 2), (20, 6, 16), (28, 5, 2), (32, 6, 18)]
            {
                patch(8, offset, old, new)?;
            }
            // Write masks are bytes. Do not copy padding from another run.
            let desc = &mut state.iter_mut().find(|(k, _)| *k == 8)?.1;
            for slot in 1..8 {
                let mask = desc.get_mut(44 + slot * 40)?;
                if *mask != 15 {
                    return None;
                }
                *mask = 0;
            }
        }
        Change::Cull => patch(10, 4, 3, 1)?,
        Change::Color => patch(15, 0, 10, 67)?,
    }
    if recipe.key() != expected {
        return None;
    }
    Some(recipe)
}

pub(in crate::pipeline) fn from_list(key: &str, source: &Listed) -> Option<Listed> {
    generate(key, || Some(source.clone()))
}

pub(in crate::pipeline) fn from_record(key: &str, source: &Record) -> Option<Listed> {
    generate(key, || super::listed(&source.body()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    #[test]
    fn manifest_is_sorted_unique_and_fail_closed() {
        assert!(RULES.windows(2).all(|p| p[0].0 < p[1].0));
        assert_eq!(
            RULES.iter().map(|r| r.1).collect::<HashSet<_>>().len(),
            RULES.len()
        );
        assert!(generate("unknown", || panic!()).is_none());
        for r in RULES {
            assert!(
                from_list(
                    r.0,
                    &Listed {
                        shaders: vec![],
                        state: Some(vec![])
                    }
                )
                .is_none()
            );
        }
    }

    #[test]
    #[ignore = "requires a local VICPSOS1 capture via KESTREL_PSO_CAPTURE"]
    fn replay_startup_only() {
        let bytes = std::fs::read(std::env::var_os("KESTREL_PSO_CAPTURE").unwrap()).unwrap();
        let (list, whole) = super::super::parse(&bytes);
        assert_eq!(whole, bytes.len() as u64);
        let (startup, later) = list.split_at(83519);
        let mut predicted = HashSet::new();
        for src in startup {
            let key = src.key();
            if let Some(extra) = from_list(&key, src) {
                // Recreate the cold path from startup subobjects alone.
                let mut record = Record::new(true);
                for (stage, hash) in &src.shaders {
                    let id = super::super::STAGES
                        .iter()
                        .position(|s| s == stage)
                        .unwrap();
                    record.shaders.push(id as u8);
                    record
                        .shaders
                        .extend(u64::from_str_radix(hash, 16).unwrap().to_le_bytes());
                    record.count += 1;
                }
                let state = record.state.as_mut().unwrap();
                for (kind, data) in src.state.as_ref().unwrap() {
                    state.extend(kind.to_le_bytes());
                    state.extend((data.len() as u32).to_le_bytes());
                    state.extend(data);
                }
                assert_eq!(from_record(&key, &record).unwrap().key(), extra.key());
                predicted.insert(extra.key());
            }
        }
        assert_eq!(predicted.len(), 59);
        assert_eq!(predicted, later.iter().take(59).map(Listed::key).collect());
    }
}
