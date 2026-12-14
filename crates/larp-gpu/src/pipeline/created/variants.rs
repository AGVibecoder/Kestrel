//! Replay only validated changes to the game's stream on a matching base.
//! Both keys include the shaders and decoded state. Refuse unknown layouts.
use super::{Listed, Record};

#[derive(Clone, Copy)]
enum Change {
    Pair(&'static [(&'static str, &'static str)], &'static [(u32, usize, u8, u8)]),
    SingleTarget,
    ArchivePair,
    Blend,
    Cull,
    Bytes(&'static [(u32, usize, u8, u8)]),
}
include!("variant_keys.rs");

// Each row contains the exact startup key, expected output key and state patch index.
// Keep only hashes and state differences here. Shader bytes come from the title.
type Rule = (&'static str, &'static str, Change);
static RULES: std::sync::LazyLock<Vec<Rule>> = std::sync::LazyLock::new(|| {
    let mut rules = BASE_RULES.to_vec();
    for row in include_str!("preload_keys.txt").lines() {
        let mut fields = row.split_ascii_whitespace();
        let base = fields.next().unwrap();
        let target = fields.next().unwrap();
        let index = fields.next().unwrap().parse::<usize>().unwrap();
        rules.push((base, target, EXTRA_PATCHES[index]));
    }
    rules.sort_unstable_by_key(|r| (r.0, r.1));
    rules
});

pub(in crate::pipeline) fn targets() -> impl Iterator<Item = &'static str> {
    RULES.iter().map(|r| r.1)
}

// A base may have more than one validated descendant, including different cull modes.
fn generate(key: &str, get: impl FnOnce() -> Option<Listed>) -> Vec<Listed> {
    let first = RULES.partition_point(|r| r.0 < key);
    let matches = &RULES[first..];
    if matches.first().is_none_or(|r| r.0 != key) {
        return Vec::new();
    }
    let Some(source) = get() else {
        return Vec::new();
    };
    matches
        .iter()
        .take_while(|r| r.0 == key)
        .filter_map(|&(_, expected, change)| apply(source.clone(), expected, change))
        .collect()
}

fn apply(mut recipe: Listed, expected: &str, change: Change) -> Option<Listed> {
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
        Change::Bytes(changes) | Change::Pair(_, changes) => {
            if let Change::Pair(pair, _) = change {
                recipe.shaders = pair.iter().map(|&(stage, hash)| (stage, hash.to_owned())).collect();
            }
            for &(kind, offset, before, after) in changes {
                let field = state
                    .iter_mut()
                    .find(|(k, _)| *k == kind)?
                    .1
                    .get_mut(offset)?;
                if *field != before {
                    return None;
                }
                *field = after;
            }
        }
        // This pair is not referenced by any of the startup PSOs. Use the
        // actual game containers, never the template's vertex/pixel programs.
        Change::ArchivePair => {
            recipe.shaders = vec![
                ("vertex", "b965de0454927785".into()),
                ("pixel", "d7330af4fc37b18b".into()),
            ];
            patch(21, 8, 7, 2)?;
            let masks = state
                .iter_mut()
                .find(|(k, _)| *k == 21)?
                .1
                .get_mut(16..18)?;
            if masks != [255, 255] {
                return None;
            }
            masks.copy_from_slice(&[0, 23]);
            let depth = &mut state.iter_mut().find(|(k, _)| *k == 16)?.1;
            if depth.as_slice() != 20u32.to_le_bytes() {
                return None;
            }
            depth.copy_from_slice(&118u32.to_le_bytes());
        }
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
    }
    if recipe.key() != expected {
        return None;
    }
    Some(recipe)
}

// Keep only verified shader/state pairs. Synthesizing the single-target
// layout on every six-target mesh exhausts AMD driver allocations.
pub(in crate::pipeline) fn from_list(key: &str, source: &Listed) -> Vec<Listed> {
    generate(key, || Some(source.clone()))
}

pub(in crate::pipeline) fn from_record(key: &str, source: &Record) -> Vec<Listed> {
    generate(key, || super::listed(&source.body()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    #[test]
    fn known_mesh_waits_have_startup_recipes() {
        for key in ["5e71343e31fd8aca2f33f833dfcf8e9b", "6a49d266490bf655f4608176a2f833e1"] {
            assert!(targets().any(|target| target == key));
        }
    }

    #[test]
    fn manifest_is_sorted_unique_and_fail_closed() {
        assert!(
            RULES
                .windows(2)
                .all(|p| (p[0].0, p[0].1) < (p[1].0, p[1].1))
        );
        assert_eq!(
            RULES.iter().map(|r| r.1).collect::<HashSet<_>>().len(),
            RULES.len()
        );
        assert!(generate("unknown", || panic!()).is_empty());
        for r in RULES.iter() {
            assert!(
                from_list(
                    r.0,
                    &Listed {
                        shaders: vec![],
                        state: Some(vec![])
                    }
                )
                .is_empty()
            );
        }
    }

    #[test]
    #[ignore = "requires a local VICPSOS1 capture via KESTREL_PSO_CAPTURE"]
    fn replay_startup_only() {
        let bytes = std::fs::read(std::env::var_os("KESTREL_PSO_CAPTURE").unwrap()).unwrap();
        let (list, whole) = super::super::parse(&bytes);
        assert_eq!(whole, bytes.len() as u64);
        let split = std::env::var("KESTREL_STARTUP_COUNT").map_or(83519, |v| v.parse().unwrap());
        let (startup, later) = list.split_at(split);
        let mut predicted = HashSet::new();
        for src in startup {
            let key = src.key();
            let extras = from_list(&key, src);
            if !extras.is_empty() {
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
                let cold = from_record(&key, &record);
                assert_eq!(
                    cold.iter().map(Listed::key).collect::<Vec<_>>(),
                    extras.iter().map(Listed::key).collect::<Vec<_>>()
                );
                predicted.extend(extras.iter().map(Listed::key));
            }
        }
        let expected: HashSet<_> = targets().map(str::to_owned).collect();
        assert_eq!(
            expected.difference(&predicted).collect::<Vec<_>>(),
            Vec::<&String>::new()
        );
        println!("{} distinct preloaded variants, {} manifest targets, {} subsequent recipes", predicted.len(), expected.len(), later.len());
        let present: HashSet<_> = startup.iter().map(Listed::key).collect();
        predicted.extend(present);
        let missing: Vec<_> = later.iter().map(Listed::key).filter(|k| !predicted.contains(k)).collect();
        assert!(missing.is_empty(), "uncovered recipes: {missing:?}");
    }
}
