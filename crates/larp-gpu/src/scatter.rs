//! GPU Compute Scatter Uploader (`LARP_OPT_SCATTER_UPLOAD`):
//! Replaces thousands of tiny per-frame `CopyBufferRegion` commands on the
//! SDMA copy queue (which stall the graphics queue behind cross-queue fence
//! waits on AMD RDNA 3) with a handful of compute shader dispatches directly
//! on the graphics queue, using root descriptors (zero descriptor heap churn)
//! and 16-byte vectorized `Load4`/`Store4` copies.

use std::sync::OnceLock;
use std::sync::Mutex;

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use crate::host::{CopyClass, CopyRef};

/// 8 MiB persistently mapped upload ring for `CopyDesc` structs (524,288 entries,
/// ~85 frames of headroom at 6,000 copies/frame before wrapping).
const DESC_RING_BYTES: usize = 8 << 20;

/// Maximum single-copy size handled by compute scatter (256 KiB). Larger copies
/// (such as the initial 174 MiB heap fill) use `CopyBufferRegion`.
const SCATTER_MAX_BYTES: u64 = 256 << 10;

/// D3D12 maximum threadgroups per Dispatch dimension.
const MAX_GROUPS: u32 = 65_535;

const SHADER_SOURCE: &str = r#"
cbuffer Params : register(b0) {
    uint base_idx;
    uint count;
};
RWByteAddressBuffer Dst : register(u0);
ByteAddressBuffer Descs : register(t0);
ByteAddressBuffer Src : register(t1);

[numthreads(32, 1, 1)]
void main(uint3 gid : SV_GroupID, uint gtid : SV_GroupIndex) {
    if (gid.x >= count) return;
    uint idx = base_idx + gid.x;
    uint4 d = Descs.Load4(idx << 4);
    uint s = d.x;
    uint o = d.y;
    uint dwords = d.z;
    if (((s | o) & 15u) == 0u) {
        uint quads = dwords >> 2;
        for (uint q = gtid; q < quads; q += 32u) {
            uint off = q << 4;
            Dst.Store4(o + off, Src.Load4(s + off));
        }
        uint tail = (quads << 2) + gtid;
        if (tail < dwords) {
            uint off = tail << 2;
            Dst.Store(o + off, Src.Load(s + off));
        }
    } else {
        for (uint i = gtid; i < dwords; i += 32u) {
            uint off = i << 2;
            Dst.Store(o + off, Src.Load(s + off));
        }
    }
}
"#;

#[repr(C)]
#[derive(Clone, Copy)]
struct CopyDesc {
    src_off: u32,
    dst_off: u32,
    dwords: u32,
    pad: u32,
}
const _: () = assert!(size_of::<CopyDesc>() == 16);

struct ScatterState {
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
    _desc_buf: ID3D12Resource,
    desc_gpu: u64,
    desc_data: *mut u8,
    cursor: Mutex<crate::gpu8::Ring>,
}

// SAFETY: D3D12 objects are free-threaded; `desc_data` is persistently mapped
// upload memory written only under the submission lock via `cursor`.
unsafe impl Send for ScatterState {}
// SAFETY: as above.
unsafe impl Sync for ScatterState {}

static STATE: OnceLock<Option<ScatterState>> = OnceLock::new();

fn state(host: &crate::host::Host) -> Option<&'static ScatterState> {
    STATE
        .get_or_init(|| ScatterState::new(host).map_err(|e| tracing::warn!("scatter upload init failed: {e}")).ok())
        .as_ref()
}

impl ScatterState {
    fn new(host: &crate::host::Host) -> Result<ScatterState, String> {
        let device = &host.device;
        let root_desc = |ty, reg| D3D12_ROOT_PARAMETER {
            ParameterType: ty,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: reg, RegisterSpace: 0 },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        };
        let params = [
            crate::host::root_param_constants(0, 2),
            root_desc(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
            root_desc(D3D12_ROOT_PARAMETER_TYPE_SRV, 0),
            root_desc(D3D12_ROOT_PARAMETER_TYPE_SRV, 1),
        ];
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: params.len() as u32,
            pParameters: params.as_ptr(),
            NumStaticSamplers: 0,
            pStaticSamplers: std::ptr::null(),
            Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
        };
        let code = crate::host::compile(SHADER_SOURCE, windows::core::s!("main"), windows::core::s!("cs_5_1"))
            .map_err(|e| format!("shader compile ({e})"))?;
        // SAFETY: live descriptor arrays and bytecode through COM calls.
        let (root, pso) = unsafe {
            let mut blob: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
            D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)
                .map_err(|e| format!("serialize root sig ({e})"))?;
            let blob = blob.ok_or("serialize root sig (no blob)")?;
            let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            let root: ID3D12RootSignature =
                device.CreateRootSignature(0, bytes).map_err(|e| format!("create root sig ({e})"))?;
            let pso: ID3D12PipelineState = device
                .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                    ..Default::default()
                })
                .map_err(|e| format!("create PSO ({e})"))?;
            (root, pso)
        };
        let (desc_buf, desc_data) = if crate::perf_flags::opt_gpu_upload_staging()
            && crate::cardmem::figures().is_some_and(|f| f.budget >= (12 << 30))
            && crate::cardmem::may_place(DESC_RING_BYTES as u64)
        {
            host.card_mapped_buffer(crate::hostmem::Pool::Upload, DESC_RING_BYTES as u64)
                .or_else(|| host.upload_buffer(crate::hostmem::Pool::Upload, DESC_RING_BYTES as u64))
        } else {
            host.upload_buffer(crate::hostmem::Pool::Upload, DESC_RING_BYTES as u64)
        }
        .ok_or("allocate descriptor ring")?;
        crate::host::name(&desc_buf, || "scatter upload descriptor ring".into());
        // SAFETY: live committed upload buffer.
        let desc_gpu = unsafe { desc_buf.GetGPUVirtualAddress() };
        tracing::info!("perf: GPU compute scatter uploader ready (8 MiB descriptor ring)");
        Ok(ScatterState { root, pso, _desc_buf: desc_buf, desc_gpu, desc_data, cursor: Mutex::default() })
    }

    /// Reserves space for `count` `CopyDesc` entries in the upload ring, returning
    /// `(gpu_va, write_ptr)`. Returns `None` if `count` exceeds the ring capacity.
    fn alloc_descs(&self, count: usize, number: u64) -> Option<(u64, *mut CopyDesc)> {
        let bytes = count.checked_mul(size_of::<CopyDesc>())?;
        let aligned = bytes.next_multiple_of(256);
        if aligned > DESC_RING_BYTES {
            return None;
        }
        let cur = self.cursor.lock().unwrap_or_else(|e|e.into_inner())
            .reserve(aligned, DESC_RING_BYTES, number, crate::host::finished())?;
        // SAFETY: `cur + bytes <= DESC_RING_BYTES` inside persistently mapped upload memory.
        let ptr = unsafe { self.desc_data.add(cur).cast::<CopyDesc>() };
        Some((self.desc_gpu + cur as u64, ptr))
    }
}

/// Whether `c` (with coalesced length `len`) can be copied by the compute scatter shader.
#[inline]
fn can_scatter(c: &CopyRef<'_>, len: u64) -> bool {
    matches!(c.class, CopyClass::Heap)
        && len >= 4
        && len <= SCATTER_MAX_BYTES
        && (c.at & 3) == 0
        && (c.offset & 3) == 0
        && (len & 3) == 0
        && c.at.checked_add(len).is_some_and(|e| e <= u32::MAX as u64)
        && c.offset.checked_add(len).is_some_and(|e| e <= u32::MAX as u64)
}

/// Ensures the scatter pipeline is compiled and ready on `host`.
pub(crate) fn is_ready(host: &crate::host::Host) -> bool {
    state(host).is_some()
}

/// Records one non-overlapping `run` of `copies` onto an open DIRECT command list:
/// eligible fed-heap copies run as batched compute scatter dispatches; all other
/// copies run as `CopyBufferRegion`. Updates `local` copy counts/bytes.
/// Returns `(did_scatter, did_copy)`.
pub(crate) unsafe fn emit_run(
    host: &crate::host::Host,
    list: &ID3D12GraphicsCommandList,
    copies: &[CopyRef<'_>],
    run: &mut [usize],
    local: &mut [u64],
    number: u64,
    enhanced: &ID3D12GraphicsCommandList7,
    barrier: &D3D12_BARRIER_GROUP,
) -> (bool, bool) {
    let Some(st) = state(host) else {
        return (false, false);
    };
    if run.len() > 2 {
        run.sort_unstable_by_key(|&i| {
            let c = &copies[i];
            (c.to.as_raw() as usize, c.from.as_raw() as usize, c.at)
        });
    }

    // Collect merged spans per (to_va, from_va) for scatterable copies, while
    // emitting any fallback CopyBufferRegion copies immediately.
    let mut descs: Vec<CopyDesc> = Vec::new();
    let mut batches: Vec<(u64, u64, u32, u32)> = Vec::new(); // (to_va, from_va, start_idx, count)
    let mut did_copy = false;
    let mut pending = Vec::new();

    let mut i = 0;
    while i < run.len() {
        let first = &copies[run[i]];
        let mut len = first.len;
        let first_index = run[i];
        let to_raw = first.to.as_raw();
        let from_raw = first.from.as_raw();
        while i + 1 < run.len() {
            let next = &copies[run[i + 1]];
            if next.class as usize == first.class as usize
                && next.to.as_raw() == to_raw
                && next.from.as_raw() == from_raw
                && first.at + len == next.at
                && first.offset + len == next.offset
            {
                len += next.len;
                i += 1;
            } else {
                break;
            }
        }
        local[2 * first.class as usize] += 1;
        local[2 * first.class as usize + 1] += len;

        if can_scatter(first, len) && len <= 32768 {
            // SAFETY: live D3D12 buffers.
            let (to_va, from_va) = unsafe { (first.to.GetGPUVirtualAddress(), first.from.GetGPUVirtualAddress()) };
            pending.push((first_index, len));
            let idx = descs.len() as u32;
            descs.push(CopyDesc {
                src_off: first.offset as u32,
                dst_off: first.at as u32,
                dwords: (len >> 2) as u32,
                pad: 0,
            });
            if let Some(last) = batches.last_mut()
                && last.0 == to_va
                && last.1 == from_va
            {
                last.3 += 1;
            } else {
                batches.push((to_va, from_va, idx, 1));
            }
        } else {
            // SAFETY: live buffers and open direct list.
            unsafe { list.CopyBufferRegion(first.to, first.at, first.from, first.offset, len) };
            did_copy = true;
        }
        i += 1;
    }

    if descs.is_empty() {
        return (false, did_copy);
    }

    // One dispatch per source/destination pair. Avoid single-copy dispatches
    // and never recycle descriptors that could still be read by the GPU.
    let worth_it = descs.len() >= 4 && descs.len() >= batches.len()*3;
    let reservation = if worth_it { st.alloc_descs(descs.len(),number) } else { None };
    let Some((descs_gpu, dst_ptr)) = reservation else {
        if worth_it { crate::gpu8::counted(0,0,0,true); }
        // Only spans that have not already been copied. In particular a
        // merged large span must not be replayed as its original fragments.
        for (idx,len) in pending {
            let c = &copies[idx];
            unsafe { list.CopyBufferRegion(c.to,c.at,c.from,c.offset,len); }
        }
        return (false, true);
    };
    crate::gpu8::counted(batches.iter().map(|b|b.3.div_ceil(MAX_GROUPS) as usize).sum(),
        descs.len(),pending.iter().map(|p|p.1).sum(),false);
    if did_copy {
        // Copy destination and UAV accesses may refer to different portions
        // of the same buffer.
        unsafe { enhanced.Barrier(std::slice::from_ref(barrier)); }
    }

    // SAFETY: `dst_ptr` points into persistently mapped upload memory for `descs.len()` entries.
    unsafe {
        std::ptr::copy_nonoverlapping(descs.as_ptr(), dst_ptr, descs.len());
        list.SetComputeRootSignature(&st.root);
        list.SetPipelineState(&st.pso);
        list.SetComputeRootShaderResourceView(2, descs_gpu);
        let mut bound_to = 0u64;
        for (to_va, from_va, start, count) in batches {
            if to_va != bound_to {
                list.SetComputeRootUnorderedAccessView(1, to_va);
                bound_to = to_va;
            }
            list.SetComputeRootShaderResourceView(3, from_va);
            let mut rem = count;
            let mut base = start;
            while rem > 0 {
                let chunk = rem.min(MAX_GROUPS);
                let params = [base, chunk];
                list.SetComputeRoot32BitConstants(0, 2, params.as_ptr().cast(), 0);
                list.Dispatch(chunk, 1, 1);
                base += chunk;
                rem -= chunk;
            }
        }
    }

    (true, did_copy)
}
