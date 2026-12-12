use larp_hle::settings;

#[test]
fn legacy_taa_cannot_override_startup_or_reset() {
    assert!(!larp_game::settings::SETTINGS.iter().any(|s| s.key == "taa"));
    let path = std::env::temp_dir().join(format!("kestrel-taa-{}.ini", std::process::id()));
    std::fs::write(&path, "[picture]\ntaa = 2\n").unwrap();
    settings::load(path.clone());
    std::fs::remove_file(path).unwrap();

    let mut block = [0u8; 65536];
    for old in [2i32, 1, 0] {
        block[0x4cc..0x4d0].copy_from_slice(&old.to_ne_bytes());
        // SAFETY: this private buffer covers the settings table and has no other users.
        unsafe { settings::applying(block.as_mut_ptr()) };
        assert_eq!(&block[0x4cc..0x4d0], &[0; 4]);
    }
}
