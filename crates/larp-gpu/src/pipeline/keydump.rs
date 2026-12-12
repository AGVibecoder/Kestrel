//! Test-only tool (Atlas Package v2.2, GPL-3.0-or-later, `larp/keydump.rs`):
//! every title pipeline the cache lists, with the key the chunk loader uses
//! (`Listed::key`, the same code the runtime looks keys up with). Not part
//! of any normal build. The input of the Atlas package's offline tools
//! (`pipeline-keys-state.tsv`).
//!
//! ```text
//! set LARP_KEYDUMP_DIR=<cache>\pipelines
//! set LARP_KEYDUMP_OUT=<work dir>\pipeline-keys-state.tsv
//! cargo test -p larp-gpu --lib keydump -- --ignored --nocapture
//! ```
//!
//! Output, tab-separated: key, quad (1 for a quad mask variant key), base
//! key, names (Kestrel keeps no table of the containers' names outside
//! diagnostics builds: `?` for each stage), graphics state
//! (`GraphicsState::describe`, empty for compute), the stages' container
//! hashes (first 16 hex of their blake3, ` ` between stages).

use std::io::Write;

#[test]
#[ignore]
fn keydump() {
    let dir = std::env::var_os("LARP_KEYDUMP_DIR").expect("LARP_KEYDUMP_DIR");
    let out = std::env::var_os("LARP_KEYDUMP_OUT").expect("LARP_KEYDUMP_OUT");
    super::blobs::use_pipeline_cache(dir.into());
    let list = super::created::list();
    let quads = super::created::quads();
    let mut file = std::io::BufWriter::new(std::fs::File::create(out).expect("output file"));
    writeln!(file, "key\tquad\tbase\tnames\tstate\thashes").unwrap();
    let (mut rows, mut quad_rows) = (0usize, 0usize);
    let mut seen = std::collections::HashSet::new();
    for listed in &list {
        let key = listed.key();
        if !seen.insert(key.clone()) {
            continue;
        }
        let names = vec!["?"; listed.shaders.len()].join(" + ");
        let hashes: Vec<&str> = listed.shaders.iter().map(|(_, hash)| hash.as_str()).collect();
        let state = format!("{}\t{}", listed.graphics().map(|g| g.describe()).unwrap_or_default(), hashes.join(" "));
        writeln!(file, "{key}\t0\t{key}\t{names}\t{state}").unwrap();
        rows += 1;
        if quads.contains(&key) {
            let quad = blake3::hash(format!("{key} quad mask").as_bytes()).to_hex()[..32].to_owned();
            writeln!(file, "{quad}\t1\t{key}\t{names} (quad mask)\t{state}").unwrap();
            quad_rows += 1;
        }
    }
    file.flush().unwrap();
    println!("keydump: {} listed, {rows} distinct keys, {quad_rows} quad mask keys", list.len());
}
