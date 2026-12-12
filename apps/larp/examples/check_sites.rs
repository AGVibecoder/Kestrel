use larp_shader::emit::{self, sites};
fn main() {
    emit::set_host_amd(true);
    emit::set_host_max_wave(64);
    emit::set_host_native16(true);
    let device = std::env::args_os()
        .any(|a| a == "--device")
        .then(|| emit::host::Host::new().unwrap());
    let fallback_only = std::env::args_os().any(|a| a == "--fallback-only");
    larp_gpu::shader_replace::open().unwrap();
    let mut fallback = 0;
    let data = std::fs::read(std::env::args_os().nth(1).expect("path to shaders.rpf")).unwrap();
    let mut seen = std::collections::HashSet::new();
    let mut ok = 0;
    for r in larp_game::sgd5::records(&data) {
        let Some(bytes) = r.unpack() else { continue };
        let hash = u64::from_str_radix(&blake3::hash(&bytes).to_hex()[..16], 16).unwrap();
        if !sites::listed(hash) || !seen.insert(hash) {
            continue;
        }
        let selected = sites::selected(hash);
        if selected && fallback_only {
            continue;
        }
        match emit::translate(&bytes) {
            Ok(mut shader) => {
                if !selected {
                    let name = format!("{hash:016x}");
                    larp_gpu::shader_replace::apply(&name, "compute", &mut shader)
                        .unwrap_or_else(|| panic!("replacement unavailable for {name}"));
                    fallback += 1;
                } else {
                    assert!(shader.root_srvs.iter().any(|&s| sites::is_rtas_slot(s)));
                }
                eprintln!("checking {hash:016x} table={selected}");
                if let Some(host) = &device {
                    if let Err(e) = host.compute_pipeline(&shader) {
                        eprintln!("{hash:016x} DX12: {e}");
                        continue;
                    }
                }
                ok += 1;
            }

            Err(e) => eprintln!("{hash:016x} {e:?}"),
        }
    }
    println!(
        "{} matched, {} passed ({fallback} replacements), {} walks listed",
        seen.len(),
        ok,
        sites::sites_listed()
    );
    assert_eq!(sites::sites_listed(), 397);
    assert_eq!(seen.len(), 64);
    assert_eq!(fallback, if sites::enabled() { 6 } else { 64 });
    assert_eq!(ok, if fallback_only { fallback } else { 64 });
}
