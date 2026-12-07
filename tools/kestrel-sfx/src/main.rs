#![windows_subsystem = "windows"]

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

const MAGIC: &[u8; 8] = b"KSTLSFX1";
const FOOTER_LEN: u64 = 32; // u64 offset + u64 len + u64 build_id + [u8; 8] magic
const FOLDER_NAME: &str = "Kestrel Devbuild";
const STAMP_NAME: &str = ".kestrel-sfx-stamp";
const VERSION_NAME: &str = ".kestrel-version";
const SYNCHRONIZE: u32 = 0x0010_0000;

#[link(name = "user32")]
unsafe extern "system" {
    fn MessageBoxW(hwnd: *mut core::ffi::c_void, text: *const u16, caption: *const u16, utype: u32) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn AllocConsole() -> i32;
    fn SetConsoleTitleW(title: *const u16) -> i32;
    fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> *mut core::ffi::c_void;
    fn WaitForSingleObject(handle: *mut core::ffi::c_void, milliseconds: u32) -> u32;
    fn CloseHandle(handle: *mut core::ffi::c_void) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn show_error(msg: &str) {
    let text = wide(msg);
    let cap = wide("Kestrel Devbuild — Portable Launcher");
    unsafe {
        MessageBoxW(core::ptr::null_mut(), text.as_ptr(), cap.as_ptr(), 0x10);
    }
}

fn open_progress_console(title_str: &str) {
    unsafe {
        if AllocConsole() != 0 {
            let title = wide(title_str);
            SetConsoleTitleW(title.as_ptr());
        }
    }
}

fn wait_for_pid(pid: u32, timeout_ms: u32) {
    if pid == 0 {
        return;
    }
    unsafe {
        let handle = OpenProcess(SYNCHRONIZE, 0, pid);
        if !handle.is_null() {
            WaitForSingleObject(handle, timeout_ms);
            CloseHandle(handle);
        }
    }
    // Brief grace period for OS file-handle release after process exit.
    thread::sleep(Duration::from_millis(150));
}

fn create_file_with_retry(dst: &Path) -> io::Result<File> {
    let mut last_err = None;
    for attempt in 0..30 {
        match File::create(dst) {
            Ok(f) => return Ok(f),
            Err(e) => {
                let retryable = e.kind() == io::ErrorKind::PermissionDenied
                    || matches!(e.raw_os_error(), Some(5) | Some(32) | Some(33));
                last_err = Some(e);
                if !retryable || attempt == 29 {
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
        }
    }
    Err(last_err.unwrap_or_else(|| io::Error::new(io::ErrorKind::Other, "create failed")))
}

fn is_preserved_user_file(rel_str: &str) -> bool {
    let lower = rel_str.replace('\\', "/").to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "launcher-settings.ini" | "game-dir.txt" | "options.ini" | "controls.ini"
    )
}

fn read_u16<R: Read>(r: &mut R) -> io::Result<u16> {
    let mut b = [0u8; 2];
    r.read_exact(&mut b)?;
    Ok(u16::from_le_bytes(b))
}

fn read_u32<R: Read>(r: &mut R) -> io::Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn read_u64<R: Read>(r: &mut R) -> io::Result<u64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(u64::from_le_bytes(b))
}

fn is_safe_rel_path(p: &Path) -> bool {
    !p.is_absolute()
        && p.components().all(|c| matches!(c, Component::Normal(_)))
        && p.components().next().is_some()
}

fn choose_target_dir(exe_dir: &Path) -> io::Result<PathBuf> {
    let beside = exe_dir.join(FOLDER_NAME);
    if fs::create_dir_all(&beside).is_ok() {
        let probe = beside.join(".write-test");
        if File::create(&probe).is_ok() {
            let _ = fs::remove_file(&probe);
            return Ok(beside);
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let fallback = PathBuf::from(local).join(FOLDER_NAME);
        fs::create_dir_all(&fallback)?;
        return Ok(fallback);
    }
    Err(io::Error::new(
        io::ErrorKind::PermissionDenied,
        "Cannot create Kestrel Devbuild folder beside this executable or in %LOCALAPPDATA%.",
    ))
}

struct CliOpts {
    extract_only: Option<PathBuf>,
    update_dir: Option<PathBuf>,
    wait_pid: Option<u32>,
    version: Option<String>,
    no_launch: bool,
}

fn parse_args() -> CliOpts {
    let args: Vec<String> = std::env::args().collect();
    let mut opts = CliOpts {
        extract_only: None,
        update_dir: None,
        wait_pid: None,
        version: None,
        no_launch: false,
    };
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--extract-only" if i + 1 < args.len() => {
                opts.extract_only = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--update-dir" if i + 1 < args.len() => {
                opts.update_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--wait-pid" if i + 1 < args.len() => {
                opts.wait_pid = args[i + 1].parse::<u32>().ok();
                i += 2;
            }
            "--version" if i + 1 < args.len() => {
                opts.version = Some(args[i + 1].clone());
                i += 2;
            }
            "--no-launch" => {
                opts.no_launch = true;
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }
    opts
}

fn extract_payload(
    file: &mut File,
    payload_offset: u64,
    build_id: u64,
    target_dir: &Path,
    interactive: bool,
    is_update: bool,
    version_override: Option<&str>,
) -> Result<(), String> {
    if interactive {
        let title = if is_update {
            "Kestrel Devbuild — Installing Update..."
        } else {
            "Kestrel Devbuild — Extracting Portable Files..."
        };
        open_progress_console(title);
        if is_update {
            println!("Kestrel Devbuild — applying update from GitHub...");
        } else {
            println!("Kestrel Devbuild (Portable) — extracting runtime files...");
        }
        println!("Target folder: {}", target_dir.display());
        println!();
    }

    file.seek(SeekFrom::Start(payload_offset))
        .map_err(|e| format!("Failed to seek payload: {e}"))?;
    let count = read_u32(file).map_err(|e| format!("Failed to read file count: {e}"))?;

    let mut comp_buf: Vec<u8> = Vec::new();
    let mut raw_buf: Vec<u8> = Vec::new();

    for idx in 0..count {
        let path_len = read_u16(file).map_err(|e| format!("Corrupt archive (path_len): {e}"))? as usize;
        let mut path_bytes = vec![0u8; path_len];
        file.read_exact(&mut path_bytes)
            .map_err(|e| format!("Corrupt archive (path): {e}"))?;
        let rel_str = String::from_utf8(path_bytes)
            .map_err(|e| format!("Corrupt archive (utf8 path): {e}"))?;
        let rel_path = Path::new(&rel_str);
        if !is_safe_rel_path(rel_path) {
            return Err(format!("Unsafe archive entry path rejected: {rel_str}"));
        }

        let comp_len = read_u32(file).map_err(|e| format!("Corrupt archive (comp_len): {e}"))? as usize;
        let raw_len = read_u32(file).map_err(|e| format!("Corrupt archive (raw_len): {e}"))? as usize;

        comp_buf.resize(comp_len, 0);
        file.read_exact(&mut comp_buf)
            .map_err(|e| format!("Corrupt archive (data for {rel_str}): {e}"))?;

        if interactive {
            print!("\r[{:3}/{:3}] {:<60}", idx + 1, count, rel_str);
            let _ = io::stdout().flush();
        }

        let dst = target_dir.join(rel_path);
        if is_preserved_user_file(&rel_str) && dst.exists() {
            continue;
        }
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create directory {}: {e}", parent.display()))?;
        }

        if raw_len == 0 {
            create_file_with_retry(&dst)
                .map_err(|e| format!("Failed to write {}: {e}", dst.display()))?;
            continue;
        }

        raw_buf.resize(raw_len, 0);
        let (out, err) = zlib_rs::decompress_slice(&mut raw_buf, &comp_buf, zlib_rs::InflateConfig::default());
        if err != zlib_rs::ReturnCode::Ok || out.len() != raw_len {
            return Err(format!(
                "Decompression failed for {rel_str} (code={err:?}, got {} expected {raw_len})",
                out.len()
            ));
        }

        let mut f = create_file_with_retry(&dst)
            .map_err(|e| format!("Failed to create {} (close Kestrel if running): {e}", dst.display()))?;
        f.write_all(out)
            .map_err(|e| format!("Failed to write {}: {e}", dst.display()))?;
    }

    let stamp_path = target_dir.join(STAMP_NAME);
    fs::write(&stamp_path, format!("{build_id:016x}\n"))
        .map_err(|e| format!("Failed to write stamp file: {e}"))?;

    if let Some(ver) = version_override {
        let ver_clean = ver.trim();
        if !ver_clean.is_empty() {
            let ver_path = target_dir.join(VERSION_NAME);
            fs::write(&ver_path, format!("{ver_clean}\n"))
                .map_err(|e| format!("Failed to write version file: {e}"))?;
        }
    }

    if interactive {
        println!("\n\nDone! Starting Kestrel Launcher...");
    }
    Ok(())
}

fn run() -> Result<(), String> {
    if !std::arch::is_x86_feature_detected!("avx2") {
        return Err(
            "This CPU does not support AVX2 (x86-64-v3).\n\nKestrel Devbuild requires a 64-bit Intel (4th gen Core or newer) or AMD (Ryzen / Excavator or newer) processor."
                .to_string(),
        );
    }

    let opts = parse_args();
    if let Some(pid) = opts.wait_pid {
        wait_for_pid(pid, 15_000);
    }

    let exe_path = std::env::current_exe().map_err(|e| format!("Cannot locate executable: {e}"))?;
    let exe_dir = exe_path
        .parent()
        .ok_or_else(|| "Cannot determine executable directory".to_string())?;

    let mut file = File::open(&exe_path).map_err(|e| format!("Cannot open self: {e}"))?;
    let total_len = file
        .metadata()
        .map_err(|e| format!("Cannot stat self: {e}"))?
        .len();
    if total_len < FOOTER_LEN {
        return Err("Executable is truncated (missing SFX footer).".to_string());
    }

    file.seek(SeekFrom::Start(total_len - FOOTER_LEN))
        .map_err(|e| format!("Seek error: {e}"))?;
    let payload_offset = read_u64(&mut file).map_err(|e| format!("Read footer error: {e}"))?;
    let payload_len = read_u64(&mut file).map_err(|e| format!("Read footer error: {e}"))?;
    let build_id = read_u64(&mut file).map_err(|e| format!("Read footer error: {e}"))?;
    let mut magic = [0u8; 8];
    file.read_exact(&mut magic).map_err(|e| format!("Read magic error: {e}"))?;
    if &magic != MAGIC || payload_offset + payload_len + FOOTER_LEN != total_len {
        return Err("Embedded Kestrel archive is missing or corrupted (re-download the file).".to_string());
    }

    let is_extract_only = opts.extract_only.is_some();
    let is_update = opts.update_dir.is_some();

    let target_dir = if let Some(dir) = &opts.extract_only {
        fs::create_dir_all(dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
        dir.clone()
    } else if let Some(dir) = &opts.update_dir {
        fs::create_dir_all(dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
        dir.clone()
    } else {
        choose_target_dir(exe_dir).map_err(|e| e.to_string())?
    };

    let existing_build_id = fs::read_to_string(target_dir.join(STAMP_NAME))
        .ok()
        .and_then(|s| u64::from_str_radix(s.trim(), 16).ok());
    let launcher = target_dir.join("Kestrel Launcher.exe");
    let engine = target_dir.join("bin").join("kestrel.exe");

    let needs_extract = is_extract_only
        || is_update
        || !launcher.exists()
        || !engine.exists()
        || existing_build_id.map(|cur| cur < build_id).unwrap_or(true);

    if needs_extract {
        let interactive = !is_extract_only && !opts.no_launch;
        extract_payload(
            &mut file,
            payload_offset,
            build_id,
            &target_dir,
            interactive,
            is_update,
            opts.version.as_deref(),
        )?;
    }

    if is_extract_only || opts.no_launch {
        return Ok(());
    }

    Command::new(&launcher)
        .current_dir(&target_dir)
        .spawn()
        .map_err(|e| format!("Failed to start {}: {e}", launcher.display()))?;

    Ok(())
}

fn main() {
    if let Err(msg) = run() {
        show_error(&msg);
        std::process::exit(1);
    }
}
