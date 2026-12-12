use larp_hle::{console, settings};
use std::fs;

#[test]
fn captures_title_before_overrides_once_per_profile() {
    // Run in a child so setting the launcher flag cannot affect other tests.
    if std::env::var_os("KESTREL_CAPTURE_TEST").is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .env("KESTREL_CAPTURE_TEST", "1")
            .env("KESTREL_CAPTURE_DEFAULTS", "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let dir = std::env::temp_dir().join(format!("kestrel-defaults-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let ini = dir.join("settings.ini");
    fs::write(&ini, "[untested]\nreflection_quality = ultra\n").unwrap();
    for (profile, suffix, original, label) in [
        (console::Console::SeriesX, "x", 0_i32, "low"),
        (console::Console::SeriesS, "s", 1_i32, "medium"),
    ] {
        console::set(profile);
        settings::load(ini.clone());
        let mut block = [0u8; larp_game::settings::BLOCK_SIZE];
        block[0x4c4..0x4c8].copy_from_slice(&original.to_le_bytes());
        block[0x4d8..0x4dc].copy_from_slice(&4_i32.to_le_bytes());
        // SAFETY: this test owns a writable, full-size settings block.
        unsafe {
            settings::applying(block.as_mut_ptr());
            settings::applying(block.as_mut_ptr());
        }
        assert_eq!(&block[0x4c4..0x4c8], &3_i32.to_le_bytes());
        let path = dir.join(format!("graphics-defaults-{suffix}.ini"));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(&format!("reflection_quality={label}\n")));
        assert!(text.contains("volumetrics_quality=4\n"));
        assert!(!text.contains("upscaler="));
        fs::remove_file(path).unwrap();
    }
    fs::remove_file(ini).unwrap();
    fs::remove_dir(dir).unwrap();
}
