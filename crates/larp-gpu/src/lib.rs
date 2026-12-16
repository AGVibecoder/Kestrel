//! D3D12.X on host D3D12.
//!
//! D3D12.X records commands from code inlined into the title, which writes
//! packets into the command list while its put pointer is below a limit and
//! calls the list's method otherwise. Our lists keep the limits at zero, so
//! every command arrives here as a call, to be run on host D3D12. The
//! title's GPU addresses are CPU addresses (console memory is unified).
//!
//! [`device`] is the device object titles create, [`dxgi`] its adapter side,
//! [`resource`] heaps and resources, [`fence`] fences, [`queue`] command
//! queues, [`list`] command allocators and lists, [`descriptor`]
//! descriptor heaps, [`root`] root signatures, [`query`] query heaps,
//! [`signature`] command signatures, [`pipeline`] pipeline states,
//! [`frame`] frame pacing, [`object`] what all console graphics objects
//! share, [`console`] which console model the title sees. Planned:
//! `present` (swap chain).

mod submitzones;
pub mod framewaits;
#[cfg(feature = "aftermath")]
mod aftermath;
mod allocators;
mod amdgen;
mod askwhy;
mod texheap;
mod barriers;
/// `LARP_DRAIN_COUNT=1`: barrier counters (Atlas Package v2.2 (GPL-3.0-or-later), Loom C15).
mod drains;
mod byteviews;
mod pix;
mod made;
mod heaps;
mod sparse;
pub mod cardmem;
mod hostmem;
mod poolheap;
pub mod heapfeed;
/// What ends the host's render passes, counted.
#[cfg(feature = "diagnostics")]
mod passes;
pub mod pager;
pub mod pieces;
/// Streamed mip levels on the card, under handles (in the title's memory's place).
pub mod mips;
mod bufobj;
/// The title's freed view slots, held back from its pool while lists in flight can name them.
pub mod slotfree;
/// Diagnostics: what each host descriptor shows, and those that show a destroyed object.
mod shows;
/// Diagnostics: the slots a material's texture-index table names, by what each names.
#[cfg(feature = "diagnostics")]
pub mod tableslots;
pub mod bvh;
pub mod dlss;
pub mod dlssfg;
pub mod slfg;
pub mod ffx;
pub mod fsr;
mod fsrfg;
mod mvfg;
pub mod capture;
pub mod startup;
pub mod console;
pub mod copyback;
#[cfg(feature = "diagnostics")]
mod constcheck;
#[cfg(feature = "diagnostics")]
pub mod passrec;
#[cfg(feature = "diagnostics")]
mod copystat;
pub mod descriptor;
pub mod device;
/// The live diagnostic log (`LARP_DIAG_LOG`), ported from Leonida's.
mod diag;
pub use diag::record_aim_input;

/// What the diagnostic log's stall probe samples threads with
/// (`larp_loader::thread_ids`, `sample_thread` and `locate`): while no frame
/// is presented it writes what every thread was doing; with
/// `LARP_CPU_PROFILE=1` it also writes where the CPU time goes
/// (`larp_loader::thread_times`, `function_start`).
pub fn stall_sampler(
    threads: fn() -> Vec<u32>,
    sample: fn(u32) -> Option<(u64, Vec<u64>)>,
    locate: fn(usize) -> String,
    times: fn(u32) -> Option<(u64, u64)>,
    function_start: fn(usize) -> usize,
) {
    diag::set_sampler(diag::Sampler { threads, sample, locate, times, function_start });
}
mod draw;
mod hud_layout;
mod perf_flags;
pub mod dxgi;
pub mod fence;
pub mod frame;
mod finals;
pub mod cardzones;
mod fillclose;
mod formatviews;
mod halves;
pub mod hdr;
pub(crate) mod hudless;
mod host;

/// Create the same process-wide device used by the title, before its startup
/// watchdog begins. A cold driver may take longer than the title's init budget.
pub fn prepare_graphics_device() -> bool {
    if let Some(device) = host::host() {
        gpu8::prepare(device);
        true
    } else {
        false
    }
}
pub mod nvapi;
pub mod neural;
mod indirect;
pub mod list;
#[cfg(feature = "diagnostics")]
mod loopreport;
pub mod object;
pub mod overlay;
mod output_mode;
pub mod pipeline;
/// Where the player is, for the parts that work by place (Atlas Package v2.2, GPL-3.0-or-later).
mod place;
mod texplaces;
mod texatlas;
mod texlinks;
mod primitive;
pub mod query;
pub mod queue;
mod queues;
mod scatter;
mod gpu8;
mod gpu9;
mod gpu10;
pub mod reflex;
pub mod regions;
pub mod resource;
pub mod root;
pub mod rootsize;
pub mod rt;
mod sampler;
pub mod shader_cache;
pub mod shader_replace;
pub mod sharpen;
mod memory;
mod shadow;
mod safecopy;
mod staging;
#[cfg(feature = "diagnostics")]
mod nullviews;
#[cfg(feature = "diagnostics")]
mod skinstat;
pub mod signature;
pub mod texevents;
#[cfg(feature = "diagnostics")]
mod pickwatch;
#[cfg(feature = "diagnostics")]
mod texlevels;
mod tdr;
mod texture;
mod titleviews;
pub mod planes;
mod stall;
pub mod streamed;
pub mod tablefill;
mod vmcalls;
mod gpu_memory;
mod resident;
mod heap_groups;
mod heap_slots;
mod heap_history;
mod xtx;
mod heap_index;
mod watch;
pub mod wcheap;
pub mod wcdemand;
#[cfg(feature = "diagnostics")]
mod writers;

pub use host::{alt_enter, on_every_report, on_failure, on_frame_thread, on_report, set_borderless};
pub use output_mode::set_present_size;
pub use hostmem::title_wc_heap;
pub use titleviews::title_memory_view;
/// For the runtime's changes of mapping (`larp-hle` xmem): `f`, a call
/// that maps (`unmap` false) or takes away (true) a view of title memory,
/// timed with our own memory-map calls in diagnostics builds.
pub fn mapping_call<T>(unmap: bool, f: impl FnOnce() -> T) -> T {
    let _zone = if unmap {
        larp_tracy::zone!("title memory: unmap a view")
    } else {
        larp_tracy::zone!("title memory: map a view")
    };
    vmcalls::timed(f, |_| if unmap { vmcalls::Vm::Unmap } else { vmcalls::Vm::Map })
}
/// The runtime's memory-map calls other than mapping a view into a
/// placeholder and taking one away ([`mapping_call`]).
#[derive(Clone, Copy)]
pub enum MappingCall {
    /// Splitting a placeholder around a range before mapping a view there,
    /// or joining the placeholders a range lies over.
    Split,
}
/// For the runtime's other memory-map calls: `f`, a call of kind `kind`,
/// timed with our own memory-map calls in diagnostics builds; `ok` says
/// whether it did what it was asked (a split that failed is counted apart).
pub fn mapping_call_of<T>(kind: MappingCall, f: impl FnOnce() -> T, ok: impl FnOnce(&T) -> bool) -> T {
    let _zone = match kind {
        MappingCall::Split => larp_tracy::zone!("title memory: split a placeholder"),
    };
    vmcalls::timed(f, |r| match kind {
        MappingCall::Split if ok(r) => vmcalls::Vm::Split,
        MappingCall::Split => vmcalls::Vm::SplitFailed,
    })
}
/// Diagnostics, for the runtime's changes of mapping: counts `n` under
/// `what` (0 scattered mappings, 1 their pages, 2 their runs of addresses
/// that follow one another, 3 pages mapped where they are shown already,
/// 4 placeholder splits not made as the range was known to be one
/// placeholder, 5 of those mappings failing all the same).
pub fn mapping_note(what: usize, n: u64) {
    #[cfg(feature = "diagnostics")]
    vmcalls::mapping_note(what, n);
    #[cfg(not(feature = "diagnostics"))]
    let _ = (what, n);
}
/// Where a change of title memory's mapping comes from ([`mapping_change`]).
#[derive(Clone, Copy)]
pub enum MappingOrigin {
    /// `XMemMapPhysicalPages` called by `XMemMapPhysicalPagesScatter`, page
    /// by page.
    Scatter,
    /// `XMemMapPhysicalPages` called by the title, returning to `at`; the
    /// title's image is at `image` (0 unknown).
    Title { at: usize, image: usize },
}
/// Diagnostics: one change of title memory's mapping from `origin`, mapping
/// (`map`) or clearing `pages` pages.
pub fn mapping_change(origin: MappingOrigin, map: bool, pages: u64) {
    #[cfg(feature = "diagnostics")]
    vmcalls::mapping_change(origin, map, pages);
    #[cfg(not(feature = "diagnostics"))]
    let _ = (origin, map, pages);
}
pub use watch::{
    ViewShort, kernel_write_begins, kernel_wrote, title_memory_reading, title_memory_remapped,
    title_memory_remapping,
    title_memory_view_again, title_memory_view_call, title_memory_view_cut, title_memory_view_short,
};
