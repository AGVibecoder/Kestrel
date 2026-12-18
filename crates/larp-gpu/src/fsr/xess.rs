//! Optional Intel XeSS SR backend for the title's FidelityFX dispatch.
//! ABI from Intel XeSS SDK de0fb9c, xess.h and xess_d3d12.h.
use super::{DEPTH_INVERTED, DISPLAY_RESOLUTION_MV, DispatchUpscale};
use std::ffi::c_void;
use std::sync::{
    OnceLock,
    atomic::{AtomicU8, Ordering::Relaxed},
};

type Ptr = *mut c_void;
#[repr(C)]
struct Init {
    output: [u32; 2],
    quality: i32,
    flags: u32,
    nodes: [u32; 2],
    buffer: Ptr,
    buffer_offset: u64,
    texture: Ptr,
    texture_offset: u64,
    library: Ptr,
}
#[repr(C)]
struct Execute {
    textures: [Ptr; 6],
    jitter: [f32; 2],
    exposure: f32,
    reset: u32,
    input: [u32; 2],
    bases: [[u32; 2]; 6],
    heap: Ptr,
    offset: u32,
}
const _: () = {
    assert!(std::mem::size_of::<Init>() == 64);
    assert!(std::mem::size_of::<Execute>() == 136);
};
struct Api {
    create: unsafe extern "C" fn(Ptr, *mut Ptr) -> i32,
    legacy: unsafe extern "C" fn(Ptr, bool) -> i32,
    init: unsafe extern "C" fn(Ptr, *const Init) -> i32,
    velocity: unsafe extern "C" fn(Ptr, f32, f32) -> i32,
    execute: unsafe extern "C" fn(Ptr, Ptr, *const Execute) -> i32,
    destroy: unsafe extern "C" fn(Ptr) -> i32,
}

fn load() -> Result<Api, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
        LoadLibraryExW,
    };
    let path = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("libxess.dll");
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: absolute, terminated path. Keep this single module loaded for all contexts.
    let module = unsafe {
        LoadLibraryExW(
            wide.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    };
    if module.is_null() {
        return Err(std::io::Error::last_os_error().to_string());
    }
    macro_rules! bind {
        ($name:expr,$ty:ty) => {{
            // SAFETY: SDK declarations above, Windows x64 calling convention.
            let proc = unsafe { GetProcAddress(module, $name.as_ptr().cast()) }
                .ok_or_else(|| format!("missing {:?}", $name))?;
            unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(proc) }
        }};
    }
    Ok(Api {
        create: bind!(
            c"xessD3D12CreateContext",
            unsafe extern "C" fn(Ptr, *mut Ptr) -> i32
        ),
        legacy: bind!(
            c"xessForceLegacyScaleFactors",
            unsafe extern "C" fn(Ptr, bool) -> i32
        ),
        init: bind!(
            c"xessD3D12Init",
            unsafe extern "C" fn(Ptr, *const Init) -> i32
        ),
        velocity: bind!(
            c"xessSetVelocityScale",
            unsafe extern "C" fn(Ptr, f32, f32) -> i32
        ),
        execute: bind!(
            c"xessD3D12Execute",
            unsafe extern "C" fn(Ptr, Ptr, *const Execute) -> i32
        ),
        destroy: bind!(c"xessDestroyContext", unsafe extern "C" fn(Ptr) -> i32),
    })
}
static ACTIVE: AtomicU8 = AtomicU8::new(0);
pub(crate) fn label() -> &'static str {
    match ACTIVE.load(Relaxed) {
        1 => "XeSS",
        2 => "OptiScaler input",
        _ => "FSR",
    }
}
pub(super) struct Session {
    api: &'static Api,
    handle: Ptr,
    output: [u32; 2],
    failed: bool,
    reset: bool,
    first: bool,
    opti: bool,
}
impl Drop for Session {
    fn drop(&mut self) {
        ACTIVE.store(0, Relaxed);
        // SAFETY: the command list retains the parent runtime through GPU completion.
        unsafe {
            (self.api.destroy)(self.handle);
        }
    }
}
fn flags(title: u32) -> u32 {
    let mut bits = 1 << 8; // automatic exposure
    if title & DISPLAY_RESOLUTION_MV != 0 {
        bits |= 1
    }
    if title & DEPTH_INVERTED != 0 {
        bits |= 2
    }
    if title & 1 == 0 {
        bits |= 1 << 6
    }
    if title & 4 != 0 {
        bits |= 1 << 7
    }
    bits
}
impl Session {
    pub(super) fn requested(device: Ptr, output: [u32; 2], title: u32) -> Option<Self> {
        let mode = std::env::var("KESTREL_SR").ok()?;
        if !matches!(mode.as_str(), "xess" | "optiscaler") {
            return None;
        }
        let result = Self::open(device, output, title, mode == "optiscaler");
        match result {
            Ok(s) => Some(s),
            Err(reason) => {
                ACTIVE.store(0, Relaxed);
                tracing::warn!(%reason,"XeSS unavailable, using AMD FSR");
                None
            }
        }
    }
    fn open(device: Ptr, output: [u32; 2], title: u32, opti: bool) -> Result<Self, String> {
        static API: OnceLock<Result<Api, String>> = OnceLock::new();
        let quality = std::env::var("KESTREL_XESS_QUALITY")
            .ok()
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(103);
        if !matches!(quality, 100..=104 | 106) || output.contains(&0) {
            return Err("invalid XeSS configuration".into());
        }
        let api = API.get_or_init(load).as_ref().map_err(Clone::clone)?;
        let mut handle = std::ptr::null_mut();
        // SAFETY: host D3D12 device and writable context handle.
        let code = unsafe { (api.create)(device, &mut handle) };
        if code < 0 || handle.is_null() {
            return Err(format!("create {code}"));
        }
        let session = Self {
            api,
            handle,
            output,
            failed: false,
            reset: false,
            first: true,
            opti,
        };
        let init = Init {
            output,
            quality,
            flags: flags(title),
            nodes: [0; 2],
            buffer: std::ptr::null_mut(),
            buffer_offset: 0,
            texture: std::ptr::null_mut(),
            texture_offset: 0,
            library: std::ptr::null_mut(),
        };
        // SAFETY: valid context. Match the launcher's existing quality ratios.
        let code = unsafe { (api.legacy)(handle, true) };
        if code < 0 {
            return Err(format!("scale factors {code}"));
        }
        let code = unsafe { (api.init)(handle, &init) };
        if code < 0 {
            return Err(format!("init {code}"));
        }
        tracing::info!(?output, quality, opti, "XeSS initialized");
        Ok(session)
    }
    pub(super) fn take_reset(&mut self) -> bool {
        std::mem::take(&mut self.reset)
    }
    pub(super) fn dispatch(&mut self, d: &DispatchUpscale) -> bool {
        if self.failed {
            return false;
        }
        let r = d.resources.map(|r| r.resource);
        let args = Execute {
            textures: [
                r[0],
                r[2],
                r[1],
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                r[6],
            ],
            jitter: [d.jitter[0], -d.jitter[1]],
            exposure: 1.,
            reset: u32::from(self.first || d.reset != 0),
            input: d.render,
            bases: [[0; 2]; 6],
            heap: std::ptr::null_mut(),
            offset: 0,
        };
        // SAFETY: parent holds the lock, transitioned resources and open host command list.
        let code = if d.upscale != self.output || d.render.contains(&0) {
            -1
        } else {
            unsafe {
                let v = (self.api.velocity)(self.handle, d.vectors_scale[0], d.vectors_scale[1]);
                if v < 0 {
                    v
                } else {
                    (self.api.execute)(self.handle, d.command_list, &args)
                }
            }
        };
        if code < 0 {
            tracing::warn!(code,render=?d.render,output=?d.upscale,"XeSS dispatch failed, switching to FSR");
            self.failed = true;
            self.reset = true;
            ACTIVE.store(0, Relaxed);
            return false;
        }
        if self.first {
            tracing::info!(render=?d.render,output=?d.upscale,"XeSS first dispatch succeeded");
            self.first = false;
        }
        ACTIVE.store(if self.opti { 2 } else { 1 }, Relaxed);
        true
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn maps_flags() {
        assert_eq!(super::flags(1), 256);
        assert_eq!(super::flags(14), 256 + 128 + 64 + 2 + 1);
    }
}
