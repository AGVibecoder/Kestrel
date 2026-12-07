use std::mem::transmute;
use std::ptr::null;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_COMMAND_LIST_TYPE_COMPUTE, D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_QUEUE_DESC,
    D3D12_COMPARISON_FUNC_EQUAL,
};

use super::{
    ALLOCATOR_IIDS, LIST_FUNCTIONS, LIST_IIDS, List, NEWER_LIST_FUNCTIONS, Object, PAGEABLE_IIDS,
    S_OK, This, Written, close, create_allocator, defer_write, new_list,
};
use crate::host::wait_test_support::{QueueGate, adapter_name, queue_state};
use crate::host::{Host, host, late};
use crate::queue::{Releaser, release_held};
use crate::queues::{COMPUTE, GRAPHICS, for_kind};

const DIRECT: u32 = D3D12_COMMAND_LIST_TYPE_DIRECT.0 as u32;
const COMPUTE_KIND: u32 = D3D12_COMMAND_LIST_TYPE_COMPUTE.0 as u32;
const EQUAL: u32 = D3D12_COMPARISON_FUNC_EQUAL.0 as u32;
const TIMEOUT: Duration = Duration::from_secs(5);

struct GuestObject(This);

impl GuestObject {
    fn slot(&self, index: usize) -> *const () {
        // All object pointers are live, and the test names slots in the
        // applicable guest interface table.
        unsafe { *(*self.0).table().add(index) }
    }
}

impl Drop for GuestObject {
    fn drop(&mut self) {
        let release: extern "system" fn(This) -> u32 = unsafe { transmute(self.slot(2)) };
        release(self.0);
    }
}

fn queue(kind: u32) -> GuestObject {
    let desc = D3D12_COMMAND_QUEUE_DESC {
        Type: if kind == COMPUTE_KIND {
            D3D12_COMMAND_LIST_TYPE_COMPUTE
        } else {
            D3D12_COMMAND_LIST_TYPE_DIRECT
        },
        ..Default::default()
    };
    let mut result = null();
    assert_eq!(
        crate::queue::create(
            null(),
            (&raw const desc).cast(),
            &PAGEABLE_IIDS[0],
            &mut result,
        ),
        S_OK
    );
    GuestObject(result)
}

fn list(kind: u32, newer: bool) -> GuestObject {
    let mut allocator = null();
    assert_eq!(
        create_allocator(null(), kind, &ALLOCATOR_IIDS[0], &mut allocator),
        S_OK
    );
    let allocator = GuestObject(allocator);
    let mut result = null();
    assert_eq!(
        new_list(kind, allocator.0, null(), &LIST_IIDS[0], &mut result),
        S_OK
    );
    // Select the guest interface independently of the global title profile.
    // The test owns the only reference and restores its count below.
    unsafe {
        (*result.cast_mut().cast::<List>()).object = Object::new(if newer {
            &NEWER_LIST_FUNCTIONS
        } else {
            &LIST_FUNCTIONS
        });
    }
    crate::object::add_ref(result);
    assert!(super::host_list(result).is_some());
    GuestObject(result)
}

fn submit(queue: &GuestObject, list: &GuestObject) {
    assert_eq!(close(list.0), S_OK);
    let execute: extern "system" fn(This, u32, *const This) = unsafe { transmute(queue.slot(10)) };
    execute(queue.0, 1, &list.0);
}

struct GuestWords {
    word: AtomicU64,
    count: AtomicU64,
}

impl GuestWords {
    const fn new(word: u64) -> Self {
        Self {
            word: AtomicU64::new(word),
            count: AtomicU64::new(0),
        }
    }

    fn address(&self) -> u64 {
        self.word.as_ptr() as u64
    }

    fn count(&self) -> u64 {
        self.count.load(Ordering::Acquire)
    }

    fn increment_after(&'static self, list: &GuestObject) {
        static ONE: u64 = 1;
        defer_write(
            list.0,
            self.count.as_ptr() as u64,
            Written::Add((&raw const ONE) as usize),
            8,
        );
    }
}

fn submit_wait32(queue: &GuestObject, newer: bool, words: &'static GuestWords, mask: u32) {
    let list = list(DIRECT, newer);
    let wait: extern "system" fn(This, u64, u32, u32, u32, u32) =
        unsafe { transmute(list.slot(if newer { 73 } else { 71 })) };
    wait(list.0, words.address(), EQUAL, 1, mask, 0);
    words.increment_after(&list);
    submit(queue, &list);
}

fn pump() {
    release_held(false, Releaser::Queue);
}

fn check_runs_once(host: &Host, words: &GuestWords, case: &str) {
    let deadline = Instant::now() + TIMEOUT;
    while words.count() == 0 && Instant::now() < deadline {
        pump();
        sleep(Duration::from_millis(1));
    }
    assert_eq!(words.count(), 1, "{case}");
    let signalled = queue_state(host, GRAPHICS).signalled;
    pump();
    assert_eq!(
        queue_state(host, GRAPHICS).signalled,
        signalled,
        "{case}: repeat poll"
    );
    assert_eq!(words.count(), 1, "{case}: repeat poll");
    println!("{case}: guest counter 1 after the command and after a repeat poll");
}

fn check_held(host: &Host, words: &GuestWords, signalled: u64, case: &str) {
    pump();
    assert_eq!(words.count(), 0, "{case}");
    assert_eq!(
        queue_state(host, GRAPHICS).signalled,
        signalled,
        "{case}: consumer submitted"
    );
    println!("{case}: guest counter 0 after processing ready work");
}

fn check_gpu_producer(host: &Host, consumer: &GuestObject) {
    // The relay can retain these addresses until completion, including
    // when an assertion fails on the test thread.
    static WORDS: GuestWords = GuestWords::new(0x0001_0000);

    let producer = queue(COMPUTE_KIND);
    let producer_list = list(COMPUTE_KIND, false);
    let graphics_before = queue_state(host, GRAPHICS).signalled;
    submit_wait32(consumer, false, &WORDS, 0xffff);
    check_held(
        host,
        &WORDS,
        graphics_before,
        "cross-queue wait before the producer",
    );

    let write: extern "system" fn(This, u64, u32, u32, u32) =
        unsafe { transmute(producer_list.slot(69)) };
    write(producer_list.0, WORDS.address(), 0x1234_0001, 0, 0);

    let compute_before = queue_state(host, COMPUTE).signalled;
    let gate = QueueGate::new(host, COMPUTE, TIMEOUT);
    submit(&producer, &producer_list);

    let compute = queue_state(host, COMPUTE);
    let graphics = queue_state(host, GRAPHICS);
    assert!(
        compute.signalled > compute_before,
        "producer was not submitted"
    );
    assert!(
        graphics.signalled > graphics_before,
        "pending masked write did not release the consumer"
    );
    assert!(
        compute_before < graphics.waited_for_other
            && graphics.waited_for_other <= compute.signalled,
        "consumer did not wait for the producer's fence: {compute:?}, {graphics:?}",
    );
    assert!(
        compute.completed < graphics.waited_for_other,
        "producer finished before the gate opened"
    );
    assert!(
        graphics.completed < graphics.signalled,
        "consumer finished while the gate was closed"
    );
    assert_eq!(WORDS.count(), 0, "consumer ran while the gate was closed");
    assert!(
        gate.is_closed(),
        "the test gate timed out during submission"
    );
    println!(
        "cross-queue wait: producer and consumer submitted, guest counter 0 with producer held"
    );

    drop(gate);
    check_runs_once(host, &WORDS, "cross-queue wait after producer completion");
}

#[test]
#[ignore = "requires a D3D12 adapter with enhanced barriers and two host queues"]
fn wait32_mask_on_guest_queues() {
    let host = host().expect("a D3D12 device with enhanced barriers");
    println!("D3D12 adapter: {}", adapter_name(host));
    assert!(late(), "test requires deferred submissions");
    assert_eq!(
        for_kind(COMPUTE_KIND),
        COMPUTE,
        "test requires separate host queues"
    );
    let consumer = queue(DIRECT);

    static LEGACY: GuestWords = GuestWords::new(0xabcd_0001);
    static NEWER: GuestWords = GuestWords::new(0xabcd_0001);
    submit_wait32(&consumer, false, &LEGACY, 0xffff);
    check_runs_once(host, &LEGACY, "legacy table masked EQUAL");
    submit_wait32(&consumer, true, &NEWER, 0xffff);
    check_runs_once(host, &NEWER, "newer table masked EQUAL");

    static CPU_PUBLISHED: GuestWords = GuestWords::new(0x0001_0000);
    let before = queue_state(host, GRAPHICS).signalled;
    submit_wait32(&consumer, false, &CPU_PUBLISHED, 0xffff);
    check_held(
        host,
        &CPU_PUBLISHED,
        before,
        "masked EQUAL with only high bits set",
    );
    CPU_PUBLISHED.word.store(0x1234_0001, Ordering::Release);
    check_runs_once(host, &CPU_PUBLISHED, "masked EQUAL after CPU publication");

    static WIDE: GuestWords = GuestWords::new(0x0000_0002_0000_0001);
    let wide_list = list(DIRECT, false);
    let wait: extern "system" fn(This, u64, u32, u64, u32) =
        unsafe { transmute(wide_list.slot(72)) };
    let reference = 0x0000_0001_0000_0001;
    wait(wide_list.0, WIDE.address(), EQUAL, reference, 0);
    WIDE.increment_after(&wide_list);
    let before = queue_state(host, GRAPHICS).signalled;
    submit(&consumer, &wide_list);
    check_held(host, &WIDE, before, "64-bit EQUAL with differing high bits");
    WIDE.word.store(reference, Ordering::Release);
    check_runs_once(host, &WIDE, "64-bit EQUAL after exact CPU publication");

    check_gpu_producer(host, &consumer);

    static ZERO_MASK: GuestWords = GuestWords::new(0xffff_ffff);
    let before = queue_state(host, GRAPHICS).signalled;
    submit_wait32(&consumer, false, &ZERO_MASK, 0);
    check_held(
        host,
        &ZERO_MASK,
        before,
        "zero mask with a nonzero reference",
    );
}

#[test]
fn masks_the_observed_word_only() {
    let word = 0x0000_0002_ABCD_0001_u64;
    use super::ValueWait;

    let wait = ValueWait {
        address: std::ptr::from_ref(&word) as u64,
        comparison: 3,
        reference: 1,
        mask: Some(0xffff),
    };
    assert!(wait.met());
    assert!(wait.holds_for(word));

    let unmasked_reference = ValueWait {
        reference: 0xABCD_0001,
        ..wait
    };
    assert!(!unmasked_reference.met());
    assert!(!unmasked_reference.holds_for(word));

    let zero_mask = ValueWait {
        mask: Some(0),
        ..wait
    };
    assert!(!zero_mask.holds_for(u64::MAX));
    let zero_reference = ValueWait {
        reference: 0,
        ..zero_mask
    };
    assert!(zero_reference.holds_for(u64::MAX));
}

/// Neural sync on a host device: the network's pass runs behind what the
/// title recorded before it and ahead of what it recorded after, in a
/// submission sent ahead and in one waited for.
#[test]
#[ignore = "requires a D3D12 adapter with enhanced barriers"]
fn the_network_runs_between_the_parts() {
    use crate::neural::stand_in::{self, BYTES, SIDE, Wires};
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::*;

    let host = host().expect("a D3D12 device with enhanced barriers");
    println!("D3D12 adapter: {}", adapter_name(host));
    assert!(late(), "test requires deferred submissions");
    let resource = |heap, desc: &D3D12_RESOURCE_DESC, state| {
        let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
        let mut made: Option<ID3D12Resource> = None;
        unsafe { host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut made) }.unwrap();
        made.unwrap()
    };
    let buffer = |heap, state, fill: u8| {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: BYTES,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let made = resource(heap, &desc, state);
        let mut data = std::ptr::null_mut();
        unsafe {
            made.Map(0, None, Some(&mut data)).unwrap();
            data.cast::<u8>().write_bytes(fill, BYTES as usize);
        }
        (made, data as usize)
    };
    let upload = |fill| buffer(D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_STATE_GENERIC_READ, fill).0;
    let readback = || buffer(D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_STATE_COPY_DEST, 0);
    let first = |at: usize| unsafe { (at as *const u8).read_volatile() };
    let picture = || {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(SIDE),
            Height: SIDE,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        resource(D3D12_HEAP_TYPE_DEFAULT, &desc, D3D12_RESOURCE_STATE_COPY_DEST)
    };
    let shown = |list: &ID3D12GraphicsCommandList, colour: &ID3D12Resource, to: &ID3D12Resource| {
        stand_in::turn(list, colour, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
        stand_in::to_buffer(list, colour, to);
        stand_in::turn(list, colour, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_DEST);
    };
    stand_in::install();
    let title_queue = queue(DIRECT);
    let colour = picture();

    // A title list, frame after frame: its copier's lists are used again.
    static WORDS: [GuestWords; 12] = [const { GuestWords::new(0) }; 12];
    for (n, words) in WORDS.iter().enumerate() {
        let (drawn, answered) = (10 + n as u8, 100 + n as u8);
        let (from, (seen, seen_at), (after, after_at)) = (upload(drawn), readback(), readback());
        *stand_in::WIRES.lock().unwrap() = Some(Wires { answer: upload(answered), seen });
        let title = list(DIRECT, false);
        super::with_state(title.0, |host, _| stand_in::from_buffer(&host.list, &from, &colour));
        super::cut_between(title.0, stand_in::between(&colour));
        super::with_state(title.0, |host, _| shown(&host.list, &colour, &after));
        words.increment_after(&title);
        submit(&title_queue, &title);
        check_runs_once(host, words, "a title list with the network between");
        assert_eq!(first(seen_at), drawn, "the network saw the picture before the title drew it");
        assert_eq!(first(after_at), answered, "what follows did not see the network's result");
    }

    // Host lists waited for, the pass behind the last of them too.
    for trailing in [false, true] {
        let (from, (seen, seen_at), (after, after_at)) = (upload(31), readback(), readback());
        *stand_in::WIRES.lock().unwrap() = Some(Wires { answer: upload(131), seen });
        let (a, b) = (super::fresh_list().unwrap(), super::fresh_list().unwrap());
        stand_in::from_buffer(&a.list, &from, &colour);
        a.set_between(stand_in::between(&colour));
        a.close();
        shown(&b.list, &colour, &after);
        b.close();
        if trailing {
            host.execute(&[&a]);
            host.execute(&[&b]);
        } else {
            host.execute(&[&a, &b]);
        }
        assert_eq!((first(seen_at), first(after_at)), (31, 131), "waited for, trailing {trailing}");
    }
    println!("the network ran between the parts in {} title lists and 2 waited-for submissions", WORDS.len());
}