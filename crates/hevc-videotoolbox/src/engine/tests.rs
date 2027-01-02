//! Exercise the real feeder and worker against a scripted decoder and V3D device.
#![allow(unsafe_code, reason = "Drive the engine's owned handles and callbacks")]

use super::{
    ASYNCHRONOUS, Engine, HIDDEN, RESET, Status, Storage, available, create, decode, destroy,
    finish, in_software, parameters, probe,
};
use crate::engine_client::Sand;
use crate::kept::RASL;
use crate::platform::DEVICE;
use crate::sample_abi::Kept;
use core::ffi::{c_char, c_void};
use core::mem::MaybeUninit;
use core::ptr::{NonNull, null_mut};
use core::sync::atomic::{AtomicPtr, Ordering};
use pectin_hevc_bitstream::Fifo;
use std::format;
use std::sync::{LazyLock, Mutex};
use std::vec;
use std::vec::Vec;

type Object = *mut c_void;

#[derive(Default)]
struct Trace {
    refuse: bool,
    opens: usize,
    closes: usize,
    takes: Vec<usize>,
    given: Vec<(u64, u32, bool, bool)>,
    emitted: Vec<(usize, u32, bool, bool)>,
    notes: Vec<i32>,
}

static TRACE: LazyLock<Mutex<Trace>> = LazyLock::new(Mutex::default);
static NESTED: AtomicPtr<Engine> = AtomicPtr::new(null_mut());

// Use the same synthetic bytes as the standalone decoder comparison.
fn sample(name: &str) -> Vec<u8> {
    let arrays = include_str!("../../../../tests/hevc/decoder_samples.h");
    let (_, rest) = arrays.split_once(&format!(" {name}[] = {{")).unwrap();
    let (bytes, _) = rest.split_once('}').unwrap();
    bytes
        .split(',')
        .map(|hex| u8::from_str_radix(hex.trim().strip_prefix("0x").unwrap(), 16).unwrap())
        .collect()
}

fn header(sps: &str) -> Vec<u8> {
    let mut data = vec![0; 23];
    data[0] = 1;
    data[22] = 3;
    for (kind, nal) in [(32, sample("vps")), (33, sample(sps)), (34, sample("pps"))] {
        data.extend([kind, 0, 1, 0, nal.len() as u8]);
        data.extend(nal);
    }
    data
}

pub(super) fn take(_: Object, token: Object, picture: &Sand, _: u32) -> Object {
    assert!(!picture.base.is_null() && picture.bytes > 0);
    assert!(picture.pitch > 0 && picture.chroma > 0);
    assert_eq!(
        (picture.x, picture.y, picture.width, picture.height),
        (0, 0, 256, 128)
    );
    assert_eq!(picture.depth, DEVICE.lock().unwrap().open.depth);
    TRACE.lock().unwrap().takes.push(token as usize);
    token
}

pub(super) unsafe fn software_open(context: Object, first: *const Kept) -> Object {
    // SAFETY: The worker or probe lends the immutable sample fields during open.
    unsafe {
        assert!(!(*first).sets.is_null());
        assert_eq!((*first).length, 1);
    }
    let mut trace = TRACE.lock().unwrap();
    if trace.refuse {
        return null_mut();
    }
    trace.opens += 1;
    context
}

pub(super) fn software_close(_: Object) {
    TRACE.lock().unwrap().closes += 1;
}

pub(super) unsafe fn software_give(_: Object, k: *mut Kept, hidden: bool, reset: bool) {
    // SAFETY: The retained sample's number, geometry and snapshot are immutable.
    let (number, depth) = unsafe {
        assert!(!(*k).sets.is_null());
        ((*k).number, (*k).depth)
    };
    let mut trace = TRACE.lock().unwrap();
    assert!(number < 512 && trace.given.len() < 512);
    trace.given.push((number, depth, hidden, reset));
}

pub(super) unsafe fn software_take(
    context: Object,
    session: Object,
    k: *mut Kept,
    status: &mut Status,
) -> Object {
    assert_eq!(context, session);
    // SAFETY: The worker holds the sample through this synchronous call.
    let (number, kind) = unsafe { ((*k).number, (*k).kind) };
    let trace = TRACE.lock().unwrap();
    let &(_, _, hidden, _) = trace.given.iter().rfind(|g| g.0 == number).unwrap();
    *status = if kind == RASL {
        Status::NoReference
    } else {
        Status::Ok
    };
    if hidden || *status != Status::Ok {
        null_mut()
    } else {
        context
    }
}

pub(super) fn note(what: *const c_char, value: i32) {
    let mut trace = TRACE.lock().unwrap();
    assert!(!what.is_null() && trace.notes.len() < 512);
    trace.notes.push(value);
}

pub(super) fn emit(_: Object, token: Object, status: Status, taken: Object, asynchronous: bool) {
    {
        let mut trace = TRACE.lock().unwrap();
        assert!(trace.emitted.len() < 512);
        trace.emitted.push((
            token as usize,
            status as u32,
            asynchronous,
            !taken.is_null(),
        ));
    }
    if let Some(engine) = NonNull::new(NESTED.swap(null_mut(), Ordering::AcqRel)) {
        // SAFETY: The synchronous outer decode and worker both hold the live engine.
        unsafe {
            assert!(in_software(engine));
            send(engine, 55, "pframe", HIDDEN);
            finish(engine);
        }
    }
}

fn client() -> Object {
    (&raw const TRACE).cast_mut().cast()
}

/// # Safety
/// Keep the engine live through entry and serialize input calls, including reentry.
unsafe fn send(engine: NonNull<Engine>, token: usize, name: &str, flags: u32) {
    let nal = sample(name);
    assert!(!nal.is_empty() && nal.len() < 256);
    let mut data = vec![nal.len() as u8];
    data.extend(nal);
    // SAFETY: The owner or worker keeps the queue alive. Tokens are opaque numbers.
    let status = unsafe { decode(engine, Some(&data), token as Object, i64::MIN, flags) };
    assert!(status == Status::Ok);
}

// Independently assemble hevc_uapi.h wire bytes from the standalone decoder.
// decoder_parity checks its pictures, output queue and FIFO against the C parser.
fn commands() -> (Vec<u8>, u32) {
    let mut bytes = Vec::new();
    // The failed setup maps two buffers before handle 3 forces a rollback.
    let mut maps = 2;
    let mut storage = Storage::new().unwrap();
    let decoder = &mut storage.decoder;
    for (id, depth, sps, pictures) in [
        (1_u32, 8, "sps8", ["idr", "pframe", "bframe", "idr"]),
        (2, 10, "sps10", ["idr", "pframe", "idr", "pframe"]),
    ] {
        for name in ["vps", sps, "pps"] {
            assert!(decoder.nal(&sample(name), 0, None).is_ok());
        }
        let frames = u32::from(decoder.sps[0].max_dpb) + 3;
        decoder.config.slots = frames;
        maps += frames + 4; // Each OPEN maps every frame and four bitstream buffers.
        for word in [1, 256, 128, depth, frames, 4] {
            bytes.extend(word.to_le_bytes());
        }
        for slot in 1..=20_u32 {
            bytes.extend(if slot <= frames { slot } else { 0 }.to_le_bytes());
        }
        for handle in frames + 1..=frames + 4 {
            bytes.extend(handle.to_le_bytes());
        }

        for name in pictures {
            while let Some(output) = decoder.queue.pop() {
                assert!(decoder.queue.release(u32::from(output.slot)).is_ok());
            }
            if name == "idr" {
                decoder.resync();
            }
            let nal = sample(name);
            let mut entries = [MaybeUninit::new(0); 8192];
            let mut count = 0;
            let mut fifo = Fifo {
                entries: &mut entries,
                count: &mut count,
            };
            assert!(decoder.nal(&nal, 0x10000, Some(&mut fifo)).is_ok());
            let Ok(picture) = decoder.finish(&mut fifo) else {
                panic!("failed to finish {name}")
            };
            assert_eq!(picture.commands, count);
            for word in [
                1,
                id,
                0,
                nal.len() as u32,
                count,
                picture.poc as u32,
                picture.config2,
                picture.segments,
                picture.ref_long,
            ] {
                bytes.extend(word.to_le_bytes());
            }
            bytes.extend([
                picture.slot,
                picture.write_motion,
                picture.has_collocated,
                picture.collocated,
                picture.ref_count,
                picture.log2_ctb,
                0,
                0,
            ]);
            let refs = usize::from(picture.ref_count);
            bytes.extend_from_slice(&picture.ref_slot[..refs]);
            bytes.extend([0; 16].into_iter().skip(refs));
            for &poc in &picture.ref_poc[..refs] {
                bytes.extend(poc.to_le_bytes());
            }
            bytes.extend([0; 64].into_iter().skip(4 * refs));
            for entry in &entries[..count as usize] {
                // SAFETY: Every slot started initialized and the FIFO writes whole words.
                bytes.extend(unsafe { entry.assume_init() }.to_le_bytes());
            }
            bytes.extend(nal);
        }
    }
    (bytes, maps)
}

fn check_trace() {
    let trace = TRACE.lock().unwrap();
    assert_eq!(trace.takes, [1, 4, 5, 7]);
    assert_eq!((trace.opens, trace.closes), (5, 5));
    assert_eq!(trace.notes, [3, 2, 0, 7, 1, 0, 6, 1, 0]);
    let mut given = vec![
        // The hardware error replays both 8-bit pictures before the B frame.
        (1, 8, true, true),
        (2, 8, true, false),
        (3, 8, false, false),
        // Each 10-bit failure replays one key picture. The timeout is permanent.
        (5, 10, true, true),
        (6, 10, false, false),
        (7, 10, true, true),
        (8, 10, false, false),
        (9, 10, false, true),
        // Software only. Picture 3 arrives recursively and RASL has no usable PPS.
        (2, 10, false, true),
        (3, 10, true, false),
        (4, 0, false, false),
    ];
    let mut emitted = Vec::new();
    for token in [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 55, 12, 13, 14] {
        let status = match token {
            10 => 4, // no reference after reset
            12 => 2, // leading picture
            13 => 1, // parameter sets only
            14 => 3, // damaged length prefix
            _ => 0,
        };
        emitted.push((
            token,
            status,
            false,
            status == 0 && !matches!(token, 2 | 55),
        ));
    }
    for i in 0..150 {
        given.push((7 + i, 10, i % 3 == 0, false));
        emitted.push((100 + i as usize, 0, true, i % 3 != 0));
    }
    assert_eq!(trace.given, given);
    assert_eq!(trace.emitted, emitted);
    drop(trace);

    let (expected_commands, expected_maps) = commands();
    let device = DEVICE.lock().unwrap();
    assert_eq!(device.sessions, 2);
    assert_eq!(device.closes, device.sessions);
    assert_eq!(device.maps, expected_maps);
    assert_eq!(device.maps, device.unmaps);
    assert_eq!(device.submissions, 8);
    assert!(!device.busy);
    let mut waits = vec![
        (1, 1, 50_000),
        (1, 2, 50_000),
        (1, 3, 50_000),
        (1, 3, 0),
        (1, 4, 50_000),
        (2, 5, 50_000),
    ];
    waits.extend([(2, 6, 50_000); 10]);
    waits.extend([(2, 6, 0), (2, 7, 50_000), (2, 8, 50_000)]);
    assert_eq!(device.waits, waits);
    assert_eq!(device.commands.len(), 38_021);
    assert_eq!(device.commands, expected_commands);
}

#[test]
fn retries_replay_format_changes_and_nested_delivery() {
    let mut data = header("sps8");
    for i in 0..data.len() {
        assert!(probe(&data[..i]).is_none());
    }
    let info = probe(&data).unwrap();
    assert_eq!((info.width, info.height, info.depth), (256, 128, 8));
    data[21] = 2;
    assert!(probe(&data).is_none());
    data[21] = 0;
    DEVICE.lock().unwrap().unavailable = true;
    assert!(!available());
    // SAFETY: The scripted callbacks and context are static. The test owns
    // the engine until destroy and serializes all calls across format changes.
    unsafe {
        assert!(create(&data, client(), false).is_none());
        DEVICE.lock().unwrap().unavailable = false;
        assert!(available());
        DEVICE.lock().unwrap().fail_map = 3;
        assert!(create(&data, client(), false).is_none());
        DEVICE.lock().unwrap().fail_map = 0;
        let engine = create(&data, client(), false).unwrap();
        assert!(!in_software(engine));
        DEVICE.lock().unwrap().busy = true;
        DEVICE.lock().unwrap().state = 1;
        send(engine, 1, "idr", 0);
        send(engine, 2, "pframe", HIDDEN);
        DEVICE.lock().unwrap().state = 2;
        send(engine, 3, "bframe", 0);
        assert!(in_software(engine));
        assert_eq!(TRACE.lock().unwrap().given.len(), 3);
        DEVICE.lock().unwrap().state = 1;
        send(engine, 4, "idr", RESET);
        assert!(!in_software(engine));
        data = header("sps10");
        assert!(parameters(engine, &data[..data.len() - 1]) == Status::Unsupported);
        assert!(parameters(engine, &data) == Status::Ok);
        send(engine, 5, "idr", RESET);
        assert_eq!(DEVICE.lock().unwrap().open.depth, 10);
        DEVICE.lock().unwrap().state = 0;
        send(engine, 6, "pframe", 0);
        assert!(in_software(engine));
        DEVICE.lock().unwrap().state = 1;
        send(engine, 7, "idr", RESET);
        assert!(!in_software(engine));
        DEVICE.lock().unwrap().state = 3;
        send(engine, 8, "pframe", 0);
        DEVICE.lock().unwrap().state = 1;
        send(engine, 9, "idr", RESET);
        assert!(in_software(engine));
        destroy(engine);
    }

    // SAFETY: The second engine has one owner. During token 11 the owner
    // waits for the nested call and drain before submitting the next token.
    unsafe {
        TRACE.lock().unwrap().refuse = true;
        assert!(create(&data, client(), true).is_none());
        TRACE.lock().unwrap().refuse = false;
        let engine = create(&data, client(), true).unwrap();
        send(engine, 10, "pframe", RESET);
        NESTED.store(engine.as_ptr(), Ordering::Release);
        send(engine, 11, "idr", 0);
        assert!(NESTED.load(Ordering::Acquire).is_null());
        let rasl = [3, 16, 1, 0x80];
        assert!(decode(engine, Some(&rasl), 12 as Object, i64::MIN, 0) == Status::Ok);
        send(engine, 13, "pps", 0);
        assert!(decode(engine, Some(&[8, 1]), 14 as Object, 0, 0) == Status::Ok);
        for i in 0..150 {
            let flags = ASYNCHRONOUS | if i % 3 == 0 { HIDDEN } else { 0 };
            send(engine, 100 + i, "pframe", flags);
        }
        finish(engine);
        destroy(engine);
    }
    check_trace();
}
