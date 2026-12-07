//! DLSS 5 Neural Rendering (NVIDIA's network, `nvngx_dlssnr.dll`) on AMD
//! Radeon cards, through RedDukeDev's `dlss5nr_runtime.dll`
//! (github.com/RedDukeDev/dlss5-nr-amd-custom, MIT), which runs the network
//! over ZLUDA and HIP. Nothing of it is part of this program: the runtime
//! is loaded from a folder the player names, only when the effect is on.
//!
//! Ported from REPOD's `victory-gpu` (`neural.rs`, `dlss5_runtime.rs`).
//!
//! It runs in the frame, right after the upscaler (FSR or DLSS) has written
//! its picture and before the title draws its interface over it, with the
//! upscaler's depth and motion vectors ([`after_upscale`]); the runtime's
//! asynchronous mode, where the network refreshes its result every so often
//! and the result follows the scene along the motion vectors between. With
//! neural sync on, every frame waits for the network instead: the title's
//! list is cut after the upscaler (`crate::list::cut_between`) and the
//! network's pass goes to the queue between the two parts ([`Between`]), so
//! its answer is for that very frame and nothing trails; the frame takes as
//! much longer as the network does. With no upscaler of ours there is no
//! such moment, and it does not run.
//!
//! The options (the menu over the game, `larp_hle::settings`, or the
//! environment): `LARP_NEURAL` the network's resolution as a part of the
//! picture's (off, 0.25 to 1), `LARP_NEURAL_STYLE` (default, natural,
//! cinematic), `LARP_NEURAL_STRENGTH` (detail, 0 to 2), `LARP_NEURAL_PRESET`
//! (default, large, small), `LARP_NEURAL_FOLLOW_MOTION` (1 or 0),
//! `LARP_NEURAL_BLEND` (frames a new result fades in over, 0 to 8),
//! `LARP_NEURAL_SYNC` (1: every frame waits for the network). The
//! runtime's folder: `LARP_NEURAL_DIR` (the folder of
//! `dlss5nr_runtime.dll`, or an extracted package above it), else
//! `dlss5nr` or `OptiScaler\dlss5nr` beside the program.

use std::ffi::{CStr, c_char, c_void};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

// The runtime's C interface (`runtime/include/dlss5nr.h`).
type LogFn = unsafe extern "C" fn(*mut c_void, i32, *const c_char);

#[repr(C)]
struct CreateInfo {
    struct_size: u32,
    device: *mut c_void,
    runtime_dir: *const u16,
    snippet_path: *const u16,
    data_dir: *const u16,
    log: Option<LogFn>,
    log_user: *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Settings {
    struct_size: u32,
    enabled: i32,
    resolution_scale: f32,
    style: i32,
    intensity: f32,
    local_tone: f32,
    local_structure: f32,
    skin_structure: f32,
    detail_strength: f32,
    max_ratio: f32,
    max_age: i32,
    encoding: i32,
    colour_strength: f32,
    exposure_mode: i32,
    exposure: f32,
    composition: i32,
    follow_motion: i32,
    network_history: i32,
    show_tracking: i32,
    passes: i32,
    keep_local_tone: i32,
    blend_frames: i32,
    network_preset: i32,
}

#[repr(C)]
struct Frame {
    struct_size: u32,
    command_list: *mut c_void,
    input: *mut c_void,
    input_state: u32,
    output: *mut c_void,
    output_state: u32,
    width: u32,
    height: u32,
    depth: *mut c_void,
    depth_state: u32,
    motion: *mut c_void,
    motion_state: u32,
    depth_width: u32,
    depth_height: u32,
    motion_width: u32,
    motion_height: u32,
    motion_scale_x: f32,
    motion_scale_y: f32,
    depth_inverted: i32,
    exposure: *mut c_void,
    exposure_state: u32,
    pre_exposure: f32,
    hdr: i32,
    reset: i32,
}

#[repr(C)]
struct Status {
    struct_size: u32,
    state: i32,
    message: [u8; 256],
    network_width: u32,
    network_height: u32,
    evaluation_ms: f32,
    evaluations_per_second: f32,
    result_age: u32,
    native_kernels: u32,
    results: u32,
    result_latency: u32,
}

type CreateFn = unsafe extern "C" fn(*const CreateInfo, *mut *mut c_void) -> i32;
type DefaultsFn = unsafe extern "C" fn(*mut Settings);
type SetFn = unsafe extern "C" fn(*mut c_void, *const Settings);
type ProcessFn = unsafe extern "C" fn(*mut c_void, *const Frame) -> i32;
type ProcessQueueFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const Frame) -> i32;
type PresentFn = unsafe extern "C" fn(*mut c_void, *mut c_void);
type StatusFn = unsafe extern "C" fn(*mut c_void, *mut Status);

struct Api {
    create: CreateFn,
    defaults: DefaultsFn,
    set: SetFn,
    process: ProcessFn,
    /// The pass of neural sync; a runtime without it runs beside the game.
    process_queue: Option<ProcessQueueFn>,
    present: PresentFn,
    status: StatusFn,
}

/// The options as they stand.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Config {
    /// The network's resolution as a part of the picture's; 0 off.
    scale: f32,
    /// 0 default, 1 natural, 2 cinematic.
    style: i32,
    /// Detail strength, 0 to 2.
    strength: f32,
    /// 0 default, 1 large, 2 small.
    preset: i32,
    /// The result follows the scene's motion vectors between refreshes.
    follow_motion: bool,
    /// Frames a new result fades in over, 0 to 8.
    blend: i32,
    /// Every frame waits for the network.
    sync: bool,
}

/// What the upscaler hands over: the picture it wrote and its guides, each
/// with the state it is in (D3D12's), and the sizes.
pub(crate) struct Upscaled<'a> {
    pub(crate) colour: (&'a ID3D12Resource, u32),
    pub(crate) size: [u32; 2],
    pub(crate) depth: (&'a ID3D12Resource, u32),
    pub(crate) motion: (&'a ID3D12Resource, u32),
    /// The size depth and motion vectors are at (the render size, or the
    /// output's when the vectors are at the output's).
    pub(crate) guides_size: [u32; 2],
    pub(crate) motion_scale: [f32; 2],
    pub(crate) depth_inverted: bool,
    pub(crate) exposure: Option<(&'a ID3D12Resource, u32)>,
    pub(crate) pre_exposure: f32,
    pub(crate) hdr: bool,
    pub(crate) reset: bool,
}

/// [`Upscaled`] kept from the recording of a list to its submission, where
/// the network's pass goes to the queue behind it (neural sync).
#[derive(Clone)]
pub(crate) struct Between {
    colour: (ID3D12Resource, u32),
    size: [u32; 2],
    depth: (ID3D12Resource, u32),
    motion: (ID3D12Resource, u32),
    guides_size: [u32; 2],
    motion_scale: [f32; 2],
    depth_inverted: bool,
    exposure: Option<(ID3D12Resource, u32)>,
    pre_exposure: f32,
    hdr: bool,
    reset: bool,
}

impl Upscaled<'_> {
    pub(crate) fn kept(&self) -> Between {
        Between {
            colour: (self.colour.0.clone(), self.colour.1),
            size: self.size,
            depth: (self.depth.0.clone(), self.depth.1),
            motion: (self.motion.0.clone(), self.motion.1),
            guides_size: self.guides_size,
            motion_scale: self.motion_scale,
            depth_inverted: self.depth_inverted,
            exposure: self.exposure.map(|(r, s)| (r.clone(), s)),
            pre_exposure: self.pre_exposure,
            hdr: self.hdr,
            reset: self.reset,
        }
    }
}

impl Between {
    fn upscaled(&self) -> Upscaled<'_> {
        Upscaled {
            colour: (&self.colour.0, self.colour.1),
            size: self.size,
            depth: (&self.depth.0, self.depth.1),
            motion: (&self.motion.0, self.motion.1),
            guides_size: self.guides_size,
            motion_scale: self.motion_scale,
            depth_inverted: self.depth_inverted,
            exposure: self.exposure.as_ref().map(|(r, s)| (r, *s)),
            pre_exposure: self.pre_exposure,
            hdr: self.hdr,
            reset: self.reset,
        }
    }
}

/// The lists that copy the network's result over the picture with neural
/// sync, each used again once the card has run it.
struct Copier {
    fence: ID3D12Fence,
    sent: u64,
    lists: Vec<(ID3D12CommandAllocator, ID3D12GraphicsCommandList, u64)>,
}

impl Copier {
    fn new(device: &ID3D12Device) -> windows::core::Result<Copier> {
        // SAFETY: a fence of the host device.
        let fence = unsafe { device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }?;
        Ok(Copier { fence, sent: 0, lists: Vec::new() })
    }

    /// `out` over `colour` on the direct queue `queue`, behind what it was
    /// sent so far.
    fn copy(
        &mut self,
        device: &ID3D12Device,
        queue: &ID3D12CommandQueue,
        out: &ID3D12Resource,
        colour: (&ID3D12Resource, u32),
    ) -> windows::core::Result<()> {
        // SAFETY: lists of ours, each opened again only after its last run;
        // the caller's textures live until this run is done.
        unsafe {
            let done = self.fence.GetCompletedValue();
            let free = match self.lists.iter().position(|l| l.2 <= done) {
                Some(free) => free,
                None => {
                    let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
                    let list: ID3D12GraphicsCommandList =
                        device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
                    list.Close()?;
                    self.lists.push((allocator, list, 0));
                    self.lists.len() - 1
                }
            };
            let (allocator, list, value) = &mut self.lists[free];
            allocator.Reset()?;
            list.Reset(&*allocator, None)?;
            copy_over(list, out, colour);
            list.Close()?;
            queue.ExecuteCommandLists(&[Some(list.cast()?)]);
            self.sent += 1;
            *value = self.sent;
            queue.Signal(&self.fence, self.sent)
        }
    }
}

struct Live {
    context: usize,
    defaults: Settings,
    applied: u64,
    output: Option<(ID3D12Resource, [u32; 2], DXGI_FORMAT)>,
    /// Results of sizes before, kept while lists that name them may run.
    retired: Vec<(ID3D12Resource, Instant)>,
    copier: Option<Copier>,
}

// SAFETY: the runtime's context and the texture are used only under `LIVE`.
unsafe impl Send for Live {}

static API: OnceLock<Option<Api>> = OnceLock::new();
static LIVE: Mutex<Option<Live>> = Mutex::new(None);
/// The runtime could not be had or refused: off for the run.
static REFUSED: AtomicBool = AtomicBool::new(false);
static WHY_REFUSED: Mutex<String> = Mutex::new(String::new());
static CONFIG: Mutex<Option<Config>> = Mutex::new(None);
static CONFIG_GEN: AtomicU64 = AtomicU64::new(1);
/// When the network last ran in a frame.
static LAST_RUN: Mutex<Option<Instant>> = Mutex::new(None);
static LAST_STATUS: Mutex<String> = Mutex::new(String::new());

macro_rules! once {
    ($level:ident, $($arg:tt)*) => {{
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| tracing::$level!($($arg)*));
    }};
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

fn parse_scale(s: &str) -> Option<f32> {
    if s.eq_ignore_ascii_case("off") {
        return Some(0.0);
    }
    let v = s.parse::<f32>().ok()?;
    Some(if v <= 0.0 { 0.0 } else { v.clamp(0.25, 1.0) })
}

fn parse_style(s: &str) -> Option<i32> {
    match s.to_ascii_lowercase().as_str() {
        "0" | "default" => Some(0),
        "1" | "natural" => Some(1),
        "2" | "cinematic" => Some(2),
        _ => None,
    }
}

fn parse_preset(s: &str) -> Option<i32> {
    match s.to_ascii_lowercase().as_str() {
        "0" | "default" => Some(0),
        "1" | "large" => Some(1),
        "2" | "small" => Some(2),
        _ => None,
    }
}

/// The options from the environment, where set; the rest at their defaults.
fn from_env() -> Config {
    Config {
        scale: env("LARP_NEURAL").and_then(|v| parse_scale(&v)).unwrap_or(0.0),
        style: env("LARP_NEURAL_STYLE").and_then(|v| parse_style(&v)).unwrap_or(0),
        strength: env("LARP_NEURAL_STRENGTH").and_then(|v| v.parse::<f32>().ok()).map_or(1.0, |v| v.clamp(0.0, 2.0)),
        preset: env("LARP_NEURAL_PRESET").and_then(|v| parse_preset(&v)).unwrap_or(0),
        follow_motion: env("LARP_NEURAL_FOLLOW_MOTION").is_none_or(|v| v != "0"),
        blend: env("LARP_NEURAL_BLEND").and_then(|v| v.parse::<i32>().ok()).map_or(4, |v| v.clamp(0, 8)),
        sync: env("LARP_NEURAL_SYNC").is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "on" | "true")),
    }
}

fn config() -> Config {
    *CONFIG.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(from_env)
}

fn change(f: impl FnOnce(&mut Config)) {
    let mut guard = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let cfg = guard.get_or_insert_with(from_env);
    let before = *cfg;
    f(cfg);
    if *cfg != before {
        CONFIG_GEN.fetch_add(1, Relaxed);
    }
}

/// The menu's network resolution: a part of the picture's, 0 off.
pub fn ask_scale(scale: f64) {
    change(|c| c.scale = if scale <= 0.0 { 0.0 } else { (scale as f32).clamp(0.25, 1.0) });
}

/// The menu's style: 0 default, 1 natural, 2 cinematic.
pub fn ask_style(style: u32) {
    change(|c| c.style = style.min(2) as i32);
}

/// The menu's detail strength, 0 to 2.
pub fn ask_strength(strength: f64) {
    change(|c| c.strength = (strength as f32).clamp(0.0, 2.0));
}

/// The menu's network preset: 0 default, 1 large, 2 small.
pub fn ask_preset(preset: u32) {
    change(|c| c.preset = preset.min(2) as i32);
}

/// The menu's motion following.
pub fn ask_follow_motion(on: bool) {
    change(|c| c.follow_motion = on);
}

/// The menu's neural sync: every frame waits for the network.
pub fn ask_sync(on: bool) {
    change(|c| c.sync = on);
}

/// Whether frames wait for the network ([`Between`]).
pub(crate) fn waits() -> bool {
    config().sync
        && api().is_some_and(|api| {
            if api.process_queue.is_none() {
                once!(warn, "DLSS 5 neural rendering: this runtime has no waiting mode (dlss5nr_process_queue); it runs beside the game");
            }
            api.process_queue.is_some()
        })
}

/// Whether the effect is asked for and has not failed.
pub(crate) fn on() -> bool {
    config().scale > 0.0 && !REFUSED.load(Relaxed)
}

/// How it stands, for the menu.
pub fn status() -> String {
    let cfg = config();
    if cfg.scale <= 0.0 {
        return String::new();
    }
    if REFUSED.load(Relaxed) {
        return format!("not running: {}", WHY_REFUSED.lock().unwrap_or_else(|e| e.into_inner()));
    }
    let ran = LAST_RUN.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|t| t.elapsed() < Duration::from_secs(2));
    if !ran {
        return "waiting for an upscaler pass (needs FSR or DLSS upscaling)".to_owned();
    }
    LAST_STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn refuse(why: String) {
    tracing::warn!("DLSS 5 neural rendering: {why}; off for this run");
    *WHY_REFUSED.lock().unwrap_or_else(|e| e.into_inner()) = why;
    REFUSED.store(true, Relaxed);
}

/// The folder of `dlss5nr_runtime.dll`.
fn dir() -> PathBuf {
    if let Some(v) = env("LARP_NEURAL_DIR") {
        let named = PathBuf::from(v);
        return find(&named).unwrap_or(named);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        let direct = parent.join("dlss5nr");
        return find(&direct).or_else(|| find(parent)).unwrap_or(direct);
    }
    PathBuf::from("dlss5nr")
}

/// The folder at or under `dir` with `dlss5nr_runtime.dll`: `dir`, its
/// `dlss5nr` or `OptiScaler\dlss5nr`, or those of a folder in it (an
/// extracted package, as `dlss5-nr-amd-custom\OptiScaler\dlss5nr`).
fn find(dir: &Path) -> Option<PathBuf> {
    let near = |base: &Path| {
        [base.to_path_buf(), base.join("dlss5nr"), base.join("OptiScaler").join("dlss5nr")]
            .into_iter()
            .find(|p| p.join("dlss5nr_runtime.dll").is_file())
    };
    if let Some(p) = near(dir) {
        return Some(p);
    }
    let mut subs: Vec<PathBuf> =
        std::fs::read_dir(dir).ok()?.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_dir()).collect();
    subs.sort();
    subs.iter().find_map(|s| near(s))
}

fn wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

unsafe extern "C" fn log(_user: *mut c_void, level: i32, message: *const c_char) {
    if message.is_null() {
        return;
    }
    // SAFETY: a C string the runtime gives for the call.
    let text = unsafe { CStr::from_ptr(message) }.to_string_lossy();
    match level {
        0 | 1 => tracing::warn!("DLSS 5 neural rendering: {text}"),
        2 => tracing::info!("DLSS 5 neural rendering: {text}"),
        _ => tracing::debug!("DLSS 5 neural rendering: {text}"),
    }
}

fn api() -> Option<&'static Api> {
    API.get_or_init(|| {
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW};
        // NVIDIA's libraries are told a card they run on (the runtime's
        // stand-in answers for it), unless the player set it.
        for key in ["DLSS5NR_ARCH_NEURAL", "DLSS5NR_ARCH_UPSCALER"] {
            if std::env::var_os(key).is_none() {
                // SAFETY: before the runtime is loaded; the variable is the
                // runtime's.
                unsafe { std::env::set_var(key, "0x1B0") };
            }
        }
        let path = dir().join("dlss5nr_runtime.dll");
        let w = wide(&path);
        // SAFETY: a library by its full path, its folder searched for what
        // it loads.
        let module = match unsafe { LoadLibraryExW(windows::core::PCWSTR(w.as_ptr()), None, LOAD_WITH_ALTERED_SEARCH_PATH) } {
            Ok(m) => m,
            Err(e) => {
                refuse(format!(
                    "{} did not load ({e}); name its folder in the launcher (Neural rendering folder) or LARP_NEURAL_DIR",
                    path.display()
                ));
                return None;
            }
        };
        tracing::info!(path = %path.display(), "DLSS 5 neural rendering: runtime loaded");
        let symbol = |name: &CStr| {
            // SAFETY: a live module; the name is a C string.
            let found = unsafe { GetProcAddress(module, windows::core::PCSTR(name.as_ptr().cast())) };
            if found.is_none() {
                refuse(format!("the runtime has no {}", name.to_string_lossy()));
            }
            found
        };
        // SAFETY: each export has the signature of `dlss5nr.h`.
        unsafe {
            Some(Api {
                create: std::mem::transmute::<_, CreateFn>(symbol(c"dlss5nr_create")?),
                defaults: std::mem::transmute::<_, DefaultsFn>(symbol(c"dlss5nr_default_settings")?),
                set: std::mem::transmute::<_, SetFn>(symbol(c"dlss5nr_set_settings")?),
                process: std::mem::transmute::<_, ProcessFn>(symbol(c"dlss5nr_process")?),
                process_queue: GetProcAddress(module, windows::core::PCSTR(c"dlss5nr_process_queue".as_ptr().cast()))
                    .map(|f| std::mem::transmute::<_, ProcessQueueFn>(f)),
                present: std::mem::transmute::<_, PresentFn>(symbol(c"dlss5nr_present")?),
                status: std::mem::transmute::<_, StatusFn>(symbol(c"dlss5nr_get_status")?),
            })
        }
    })
    .as_ref()
}

fn settings(base: Settings, cfg: Config) -> Settings {
    let mut s = base;
    s.struct_size = size_of::<Settings>() as u32;
    s.enabled = i32::from(cfg.scale > 0.0);
    s.resolution_scale = if cfg.scale > 0.0 { cfg.scale } else { 0.5 };
    s.style = cfg.style;
    s.detail_strength = cfg.strength;
    s.follow_motion = i32::from(cfg.follow_motion);
    s.network_preset = cfg.preset;
    // With neural sync each result is for its own frame: none fades in.
    s.blend_frames = if cfg.sync { 0 } else { cfg.blend };
    s
}

fn start(device: &ID3D12Device, api: &Api) -> Option<Live> {
    let d = dir();
    let dw = wide(&d);
    let info = CreateInfo {
        struct_size: size_of::<CreateInfo>() as u32,
        device: device.as_raw(),
        runtime_dir: dw.as_ptr(),
        snippet_path: null(),
        data_dir: null(),
        log: Some(log),
        log_user: null_mut(),
    };
    let mut context = null_mut();
    // SAFETY: a live device; the description and its string outlive the call.
    if unsafe { (api.create)(&info, &mut context) } != 0 || context.is_null() {
        refuse(format!("the runtime in {} refused to start (its log: cache\\dlss5nr.log there)", d.display()));
        return None;
    }
    // SAFETY: zeroed is a valid description; the runtime fills it.
    let mut defaults: Settings = unsafe { std::mem::zeroed() };
    defaults.struct_size = size_of::<Settings>() as u32;
    // SAFETY: as above.
    unsafe { (api.defaults)(&mut defaults) };
    let cfg = config();
    let applied = CONFIG_GEN.load(Relaxed);
    // SAFETY: a live context.
    unsafe { (api.set)(context, &settings(defaults, cfg)) };
    tracing::info!(
        dir = %d.display(),
        scale = cfg.scale,
        style = cfg.style,
        strength = cfg.strength,
        preset = cfg.preset,
        follow_motion = cfg.follow_motion,
        sync = cfg.sync,
        "DLSS 5 neural rendering: runtime started (the network loads in the background)"
    );
    Some(Live { context: context as usize, defaults, applied, output: None, retired: Vec::new(), copier: None })
}

/// The texture the network writes, of the picture's size and format.
fn output(device: &ID3D12Device, live: &mut Live, size: [u32; 2], format: DXGI_FORMAT) -> Option<ID3D12Resource> {
    if let Some((t, s, f)) = &live.output
        && *s == size
        && *f == format
    {
        return Some(t.clone());
    }
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(size[0]),
        Height: size[1],
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let mut texture: Option<ID3D12Resource> = None;
    // SAFETY: a plain 2D texture on the host device.
    let made = unsafe {
        device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut texture)
    };
    if let Err(e) = made {
        refuse(format!("no texture for its result ({e}, format {})", format.0));
        return None;
    }
    let texture = texture?;
    live.retired.retain(|(_, since)| since.elapsed() < Duration::from_secs(10));
    if let Some((old, ..)) = live.output.replace((texture.clone(), size, format)) {
        live.retired.push((old, Instant::now()));
    }
    Some(texture)
}

fn transition(resource: &ID3D12Resource, before: D3D12_RESOURCE_STATES, after: D3D12_RESOURCE_STATES) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                // SAFETY: the pointer lent, not counted (the field is never
                // dropped); the barrier is used while `resource` is held.
                pResource: unsafe { std::mem::transmute_copy(resource) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
    }
}

/// Formats the result texture cannot be made in (typeless ones).
fn typeless(format: DXGI_FORMAT) -> bool {
    matches!(
        format,
        DXGI_FORMAT_R16G16B16A16_TYPELESS
            | DXGI_FORMAT_R8G8B8A8_TYPELESS
            | DXGI_FORMAT_B8G8R8A8_TYPELESS
            | DXGI_FORMAT_R10G10B10A2_TYPELESS
            | DXGI_FORMAT_R32G32B32A32_TYPELESS
            | DXGI_FORMAT_UNKNOWN
    )
}

/// Records `out` (in the common state) copied over `colour`, each left in
/// the state it was in.
///
/// # Safety
/// `list` is open and the textures live until it has run.
unsafe fn copy_over(list: &ID3D12GraphicsCommandList, out: &ID3D12Resource, colour: (&ID3D12Resource, u32)) {
    let (colour, state) = (colour.0, D3D12_RESOURCE_STATES(colour.1 as i32));
    // SAFETY: the caller's promise.
    unsafe {
        let mut before = vec![transition(out, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_SOURCE)];
        if state != D3D12_RESOURCE_STATE_COPY_DEST {
            before.push(transition(colour, state, D3D12_RESOURCE_STATE_COPY_DEST));
        }
        list.ResourceBarrier(&before);
        list.CopyResource(colour, out);
        let mut after = vec![transition(out, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COMMON)];
        if state != D3D12_RESOURCE_STATE_COPY_DEST {
            after.push(transition(colour, D3D12_RESOURCE_STATE_COPY_DEST, state));
        }
        list.ResourceBarrier(&after);
    }
}

/// The runtime, started at the first frame and told the options as they
/// stand, and the texture its result for `up` goes to: given to `f`.
fn with_live<R>(up: &Upscaled, f: impl FnOnce(&ID3D12Device, &Api, &mut Live, &ID3D12Resource) -> Option<R>) -> Option<R> {
    if !on() {
        return None;
    }
    let host = crate::host::host()?;
    let api = api()?;
    // SAFETY: a live texture.
    let format = unsafe { up.colour.0.GetDesc() }.Format;
    if typeless(format) {
        once!(warn, format = format.0, "DLSS 5 neural rendering: the upscaled picture is of a typeless format; not run");
        return None;
    }
    let mut guard = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = Some(start(&host.device, api)?);
    }
    let live = guard.as_mut()?;
    let generation = CONFIG_GEN.load(Relaxed);
    if live.applied != generation {
        // SAFETY: a live context.
        unsafe { (api.set)(live.context as *mut c_void, &settings(live.defaults, config())) };
        live.applied = generation;
    }
    let out = output(&host.device, live, up.size, format)?;
    f(&host.device, api, live, &out)
}

/// The runtime's description of a frame, recorded into `list` (null: the
/// runtime sends lists of its own).
fn frame(up: &Upscaled, list: *mut c_void, out: &ID3D12Resource) -> Frame {
    let (exposure, exposure_state) = up.exposure.map_or((null_mut(), 0), |(r, s)| (r.as_raw(), s));
    Frame {
        struct_size: size_of::<Frame>() as u32,
        command_list: list,
        input: up.colour.0.as_raw(),
        input_state: up.colour.1,
        output: out.as_raw(),
        output_state: 0,
        width: up.size[0],
        height: up.size[1],
        depth: up.depth.0.as_raw(),
        depth_state: up.depth.1,
        motion: up.motion.0.as_raw(),
        motion_state: up.motion.1,
        depth_width: up.guides_size[0],
        depth_height: up.guides_size[1],
        motion_width: up.guides_size[0],
        motion_height: up.guides_size[1],
        motion_scale_x: if up.motion_scale[0] == 0.0 { 1.0 } else { up.motion_scale[0] },
        motion_scale_y: if up.motion_scale[1] == 0.0 { 1.0 } else { up.motion_scale[1] },
        depth_inverted: i32::from(up.depth_inverted),
        exposure,
        exposure_state,
        pre_exposure: if up.pre_exposure > 0.0 { up.pre_exposure } else { 1.0 },
        hdr: i32::from(up.hdr),
        reset: i32::from(up.reset),
    }
}

fn ran() {
    *LAST_RUN.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
}

/// Right after the upscaler wrote `up.colour` on `list`: the network's
/// pass recorded there, and its result copied back over the picture, each
/// resource left in the state it was given in. Whether it recorded; the
/// caller then takes the list's state as foreign (the runtime sets its own
/// root signature, heaps and pipeline).
pub(crate) fn after_upscale(list: &ID3D12GraphicsCommandList, up: &Upscaled) -> bool {
    with_live(up, |_, api, live, out| {
        // SAFETY: a live context, an open host list, live textures in the
        // states given.
        let code = unsafe { (api.process)(live.context as *mut c_void, &frame(up, list.as_raw(), out)) };
        if code != 0 {
            once!(warn, code, "DLSS 5 neural rendering: a frame was refused; shown without it (said once)");
            return None;
        }
        // SAFETY: an open list; the picture is held by it, the result by
        // `live` (and for a while after it is replaced).
        unsafe { copy_over(list, out, up.colour) };
        ran();
        Some(())
    })
    .is_some()
}

impl Between {
    /// The list that ends with the upscaler's pass has gone to `queue`, and
    /// nothing after it: the network's pass for that picture sent there, and
    /// its result copied over it. What is sent to the queue next runs behind
    /// both. The picture stays as it is where the network is not ready or
    /// refuses. The submission's thread, under its lock.
    pub(crate) fn run(&self, queue: &ID3D12CommandQueue) {
        // SAFETY: a plain query.
        if unsafe { queue.GetDesc() }.Type != D3D12_COMMAND_LIST_TYPE_DIRECT {
            once!(warn, "DLSS 5 neural rendering: the upscaler ran on the compute queue; neural sync does not run there");
            return;
        }
        let up = self.upscaled();
        with_live(&up, |device, api, live, out| {
            let process = api.process_queue?;
            // Made first: a pass whose result cannot be shown is not run.
            if live.copier.is_none() {
                match Copier::new(device) {
                    Ok(copier) => live.copier = Some(copier),
                    Err(e) => {
                        refuse(format!("no fence for neural sync ({e})"));
                        return None;
                    }
                }
            }
            // SAFETY: a live context, a direct queue that was sent all the
            // picture needs, live textures in the states given.
            let code = unsafe { process(live.context as *mut c_void, queue.as_raw(), &frame(&up, null_mut(), out)) };
            if code != 0 {
                once!(warn, code, "DLSS 5 neural rendering: a frame was refused; shown without it (said once)");
                return None;
            }
            if let Err(e) = live.copier.as_mut()?.copy(device, queue, out, up.colour) {
                refuse(format!("its result could not be copied ({e})"));
                return None;
            }
            once!(info, "DLSS 5 neural rendering: neural sync on, each frame waits for the network");
            ran();
            Some(())
        });
    }
}
/// At each present: the runtime told the frame's work went to `queue`, and
/// once a second its status read (for the menu and the log).
pub(crate) fn presented(queue: &ID3D12CommandQueue) {
    let guard = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(live) = guard.as_ref() else { return };
    let Some(api) = API.get().and_then(Option::as_ref) else { return };
    // SAFETY: a live context and the queue the frame's lists went to.
    unsafe { (api.present)(live.context as *mut c_void, queue.as_raw()) };
    static POLLED: Mutex<Option<Instant>> = Mutex::new(None);
    let mut polled = POLLED.lock().unwrap_or_else(|e| e.into_inner());
    if polled.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
        return;
    }
    *polled = Some(Instant::now());
    // SAFETY: zeroed is a valid status; the runtime fills it.
    let mut st: Status = unsafe { std::mem::zeroed() };
    st.struct_size = size_of::<Status>() as u32;
    // SAFETY: a live context.
    unsafe { (api.status)(live.context as *mut c_void, &mut st) };
    let len = st.message.iter().position(|&b| b == 0).unwrap_or(st.message.len());
    let message = String::from_utf8_lossy(&st.message[..len]).into_owned();
    let line = match st.state {
        2 => format!("failed: {message}"),
        _ if st.results == 0 => format!("starting: {message}"),
        _ => format!(
            "network {}x{}, {:.1} ms, {:.1} refreshes/s",
            st.network_width, st.network_height, st.evaluation_ms, st.evaluations_per_second
        ),
    };
    *LAST_STATUS.lock().unwrap_or_else(|e| e.into_inner()) = line.clone();
    static LOGGED: Mutex<Option<Instant>> = Mutex::new(None);
    let mut logged = LOGGED.lock().unwrap_or_else(|e| e.into_inner());
    if logged.is_none_or(|t| t.elapsed() >= Duration::from_secs(10)) {
        *logged = Some(Instant::now());
        tracing::info!(state = st.state, results = st.results, native_kernels = st.native_kernels, "DLSS 5 neural rendering: {line}");
    }
    if st.state == 2 {
        drop(logged);
        refuse(format!("the runtime failed: {message}"));
    }
}

/// A stand-in for the runtime, for tests of neural sync on a host device:
/// it notes the picture it is given and answers with one colour.
#[cfg(test)]
pub(crate) mod stand_in {
    use super::*;

    pub(crate) const SIDE: u32 = 64;
    const PITCH: u32 = 256;
    pub(crate) const BYTES: u64 = (PITCH * SIDE) as u64;

    /// What the stand-in copies its answer from, and where it copies the
    /// picture it was given.
    pub(crate) struct Wires {
        pub(crate) answer: ID3D12Resource,
        pub(crate) seen: ID3D12Resource,
    }
    pub(crate) static WIRES: Mutex<Option<Wires>> = Mutex::new(None);
    /// Its lists, kept for the process's life.
    static SENT: Mutex<Vec<(ID3D12CommandAllocator, ID3D12GraphicsCommandList)>> = Mutex::new(Vec::new());

    unsafe extern "C" fn create(_: *const CreateInfo, out: *mut *mut c_void) -> i32 {
        // SAFETY: the caller's place for the context.
        unsafe { *out = std::ptr::dangling_mut::<u64>().cast() };
        0
    }
    unsafe extern "C" fn defaults(_: *mut Settings) {}
    unsafe extern "C" fn set(_: *mut c_void, _: *const Settings) {}
    unsafe extern "C" fn process(_: *mut c_void, _: *const Frame) -> i32 {
        panic!("neural sync used the pass that runs beside the game")
    }
    unsafe extern "C" fn present(_: *mut c_void, _: *mut c_void) {}
    unsafe extern "C" fn status(_: *mut c_void, _: *mut Status) {}

    unsafe extern "C" fn process_queue(_: *mut c_void, queue: *mut c_void, frame: *const Frame) -> i32 {
        // SAFETY: the interface's promises: a live queue and textures.
        unsafe {
            let frame = &*frame;
            let queue = ID3D12CommandQueue::from_raw_borrowed(&queue).unwrap();
            let input = ID3D12Resource::from_raw_borrowed(&frame.input).unwrap();
            let output = ID3D12Resource::from_raw_borrowed(&frame.output).unwrap();
            let wires = WIRES.lock().unwrap();
            let wires = wires.as_ref().unwrap();
            let device = &crate::host::host().unwrap().device;
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
            let list: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).unwrap();
            let (given, read) = (D3D12_RESOURCE_STATES(frame.input_state as i32), D3D12_RESOURCE_STATE_COPY_SOURCE);
            let (common, written) = (D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST);
            list.ResourceBarrier(&[transition(input, given, read), transition(output, common, written)]);
            to_buffer(&list, input, &wires.seen);
            from_buffer(&list, &wires.answer, output);
            list.ResourceBarrier(&[transition(input, read, given), transition(output, written, common)]);
            list.Close().unwrap();
            queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
            SENT.lock().unwrap().push((allocator, list));
        }
        0
    }

    /// In place of the runtime, with neural sync on.
    pub(crate) fn install() {
        let api = Api { create, defaults, set, process, process_queue: Some(process_queue), present, status };
        assert!(API.set(Some(api)).is_ok(), "the runtime was loaded already");
        ask_scale(0.5);
        ask_sync(true);
        assert!(waits());
    }

    fn places(texture: &ID3D12Resource, buffer: &ID3D12Resource) -> [D3D12_TEXTURE_COPY_LOCATION; 2] {
        // SAFETY: pointers lent, not counted; used while both are held.
        unsafe {
            [
                D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(texture),
                    Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
                },
                D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(buffer),
                    Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                        PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                            Offset: 0,
                            Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                                Width: SIDE,
                                Height: SIDE,
                                Depth: 1,
                                RowPitch: PITCH,
                            },
                        },
                    },
                },
            ]
        }
    }

    /// `texture` (a copy source) into `buffer`.
    pub(crate) fn to_buffer(list: &ID3D12GraphicsCommandList, texture: &ID3D12Resource, buffer: &ID3D12Resource) {
        let [t, b] = places(texture, buffer);
        // SAFETY: an open list and live resources.
        unsafe { list.CopyTextureRegion(&b, 0, 0, 0, &t, None) };
    }

    /// `buffer` into `texture` (a copy destination).
    pub(crate) fn from_buffer(list: &ID3D12GraphicsCommandList, buffer: &ID3D12Resource, texture: &ID3D12Resource) {
        let [t, b] = places(texture, buffer);
        // SAFETY: as above.
        unsafe { list.CopyTextureRegion(&t, 0, 0, 0, &b, None) };
    }

    pub(crate) fn turn(list: &ID3D12GraphicsCommandList, texture: &ID3D12Resource, from: D3D12_RESOURCE_STATES, to: D3D12_RESOURCE_STATES) {
        // SAFETY: as above.
        unsafe { list.ResourceBarrier(&[transition(texture, from, to)]) };
    }

    /// The pass behind a list whose picture is `colour`, left as a copy
    /// destination.
    pub(crate) fn between(colour: &ID3D12Resource) -> Between {
        let colour = (colour, D3D12_RESOURCE_STATE_COPY_DEST.0 as u32);
        Upscaled {
            colour,
            size: [SIDE; 2],
            depth: colour,
            motion: colour,
            guides_size: [SIDE; 2],
            motion_scale: [1.0; 2],
            depth_inverted: false,
            exposure: None,
            pre_exposure: 1.0,
            hdr: false,
            reset: false,
        }
        .kept()
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_options() {
        assert_eq!(parse_scale("off"), Some(0.0));
        assert_eq!(parse_scale("0.1"), Some(0.25));
        assert_eq!(parse_scale("0.5"), Some(0.5));
        assert_eq!(parse_scale("2"), Some(1.0));
        assert_eq!(parse_style("Natural"), Some(1));
        assert_eq!(parse_style("x"), None);
        assert_eq!(parse_preset("small"), Some(2));
    }

    #[test]
    fn a_waiting_frame_takes_its_own_result_at_once() {
        // SAFETY: zeroed is a valid description.
        let base: Settings = unsafe { std::mem::zeroed() };
        let mut cfg = Config { scale: 0.5, style: 0, strength: 1.0, preset: 0, follow_motion: true, blend: 4, sync: false };
        assert_eq!(settings(base, cfg).blend_frames, 4);
        cfg.sync = true;
        assert_eq!(settings(base, cfg).blend_frames, 0);
    }
}
