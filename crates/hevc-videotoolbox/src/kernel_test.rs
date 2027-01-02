//! Drive all ten V3D client operations with the original kern_parity.c replies.
#![deny(
    unsafe_code,
    unsafe_op_in_unsafe_fn,
    clippy::undocumented_unsafe_blocks
)]

mod kern_ffi;
mod kern_v3d;
#[path = "kernel_test/iokit.rs"]
mod platform;

use core::mem::{MaybeUninit, offset_of, take};
use kern_ffi::{Buffer, Caps, Client, Job, Open};
use kern_v3d::Submission;
use platform::{Reply, check_calls, script, status};

const SERVICE: u32 = 11;
const CONNECTION: u32 = 23;
const SESSION: u32 = 49;
const BUFFER: u32 = 31;
const SERIAL: u64 = 0x1234_5678_9abc_def0;
const REQUEST_BYTES: usize = 0x1_0000_2000;
static CLIENT: Client = Client { conn: CONNECTION };

fn connections() {
    for i in 0..4 {
        script(Reply {
            service: if i == 0 { 0 } else { SERVICE },
            status: if i == 1 { -1 } else { 0 },
            connection: if i == 2 { 0 } else { CONNECTION },
            ..Reply::default()
        });
        let mut slot = MaybeUninit::new(Client { conn: 99 });
        let result = Client::connect();
        if i == 0 {
            check_calls(&["match", "lookup"]);
        } else {
            check_calls(&["match", "lookup", "open", "release"]);
        }
        assert_eq!(result.is_some(), i == 3);
        let client = slot.write(result.unwrap_or_default());
        assert_eq!(client.conn, if i == 3 { CONNECTION } else { 0 });
        status(-1);
        drop(take(client));
        check_calls(if i == 3 { &["disconnect"] } else { &[] });
        assert_eq!(client.conn, 0);
    }
}

fn capabilities() {
    for i in 0..5 {
        let version = if i == 1 { 2 } else { 1 };
        let available = if i == 2 { 2 } else { 1 };
        let mut expected = [version, available, 3840, 2160, 8_294_400, 10, 2, 0];
        script(Reply {
            caps: expected,
            caps_bytes: if i == 3 { 8 } else { 32 },
            status: if i == 4 { -1 } else { 0 },
            ..Reply::default()
        });
        // The original query adapter initialized all fields before IOKit
        // could replace any prefix, including on an error.
        let mut storage = MaybeUninit::<Caps>::uninit();
        let caps = storage.write(Caps::default());
        assert_eq!(CLIENT.query(caps), i == 0);
        check_calls(&["query"]);
        if i == 3 {
            expected[2..].fill(0);
        }
        assert_eq!(
            [
                caps.version,
                caps.available,
                caps.max_width,
                caps.max_height,
                caps.max_luma,
                caps.max_depth,
                caps.max_sessions,
                caps.reserved,
            ],
            expected
        );
    }
}

fn empty(buffer: &Buffer) {
    assert_eq!(buffer.handle, 0);
    assert!(buffer.map.is_null());
    assert_eq!((buffer.size, buffer.mapped), (0, 0));
}

#[allow(
    unsafe_code,
    reason = "Return each scripted mapping to its client exactly once"
)]
fn buffers() {
    let mut mapping = 0_u8;
    let calls: &[&[&str]] = &[
        &["create"],
        &["create"],
        &["create", "map", "free"],
        &["create", "map", "unmap", "free"],
        &["create", "map", "unmap", "free"],
        &["create", "map"],
    ];
    for (i, expected) in calls.iter().enumerate() {
        let mapped = if i == 3 {
            REQUEST_BYTES - 1
        } else {
            REQUEST_BYTES + 8192
        };
        script(Reply {
            status: if i == 0 { -1 } else { 0 },
            handle: if i == 1 { 0 } else { u64::from(BUFFER) },
            address: if i == 2 { 0 } else { (&raw mut mapping) as u64 },
            mapped: mapped as u64,
            map_status: if i == 4 { -1 } else { 0 },
            ..Reply::default()
        });
        let result = CLIENT.create(REQUEST_BYTES);
        check_calls(expected);
        assert_eq!(result.is_some(), i == 5);
        let mut buffer = result.unwrap_or_default();
        if i == 5 {
            assert_eq!(buffer.handle, BUFFER);
            assert_eq!(buffer.map, &raw mut mapping);
            assert_eq!((buffer.size, buffer.mapped), (REQUEST_BYTES, mapped));
            for code in [0, -1] {
                status(code);
                // SAFETY: The script only checks the handle. No mapping bytes
                // are accessed by this test or by the synchronous mock.
                assert_eq!(unsafe { CLIENT.sync(&buffer) }, code == 0);
                check_calls(&["sync"]);
            }
        } else {
            empty(&buffer);
        }
        // SAFETY: This is the unique descriptor, empty or owned by CLIENT.
        unsafe { CLIENT.destroy(&mut buffer) };
        check_calls(if i == 5 { &["unmap", "free"] } else { &[] });
        empty(&buffer);
    }
}

#[allow(
    unsafe_code,
    reason = "Lend the scripted client's buffer and session handles"
)]
fn sessions() {
    let mut open = Open {
        version: 1,
        width: 3840,
        height: 2160,
        depth: 10,
        frames: 1,
        bitstreams: 1,
        ..Open::default()
    };
    open.frame_bo[0] = BUFFER;
    open.bitstream_bo[0] = 42;
    let mut message = [0_u32; 30];
    message[..7].copy_from_slice(&[1, 3840, 2160, 10, 1, 1, BUFFER]);
    message[26] = 42;
    for i in 0..3 {
        script(Reply {
            message: message.into_iter().flat_map(u32::to_le_bytes).collect(),
            output: [SERIAL, 0],
            count: u32::from(i != 0),
            status: if i == 1 { -1 } else { 0 },
            ..Reply::default()
        });
        // SAFETY: Both handles are live in the script throughout the call.
        let result = unsafe { CLIENT.open(&open) };
        check_calls(&["session"]);
        assert_eq!(result.is_some(), i == 2);
        assert_eq!(
            result.unwrap_or(99),
            if i == 2 { SERIAL as u32 } else { 99 }
        );
    }
    // SAFETY: SESSION is the scripted idle session on CLIENT.
    unsafe { CLIENT.close(SESSION) };
    check_calls(&["close"]);
}

#[repr(C)]
struct Packed {
    job: Job,
    fifo: [u8; 8192 * 8],
}

const _: () = {
    assert!(offset_of!(Packed, fifo) == 124);
    assert!(size_of::<Submission>() == 4);
};

#[allow(
    unsafe_code,
    reason = "Submit an aligned job and its packed trailing FIFO"
)]
fn submissions() {
    let mut packed = Packed {
        job: Job {
            version: 1,
            session: SESSION,
            poc: -12,
            ..Job::default()
        },
        fifo: core::array::from_fn(|i| i as u8),
    };
    for entries in [0, 3, 8192] {
        packed.job.fifo_entries = entries;
        let mut message = vec![0; 124];
        message[..4].copy_from_slice(&1_u32.to_le_bytes());
        message[4..8].copy_from_slice(&SESSION.to_le_bytes());
        message[16..20].copy_from_slice(&entries.to_le_bytes());
        message[20..24].copy_from_slice(&(-12_i32).to_le_bytes());
        message.extend((0..entries * 8).map(|i| i as u8));
        for (code, count, expected) in [
            (0_u32, 1, 0),
            (0, 0, 2),
            (u32::MAX, 1, 2),
            (0xe000_02d5, 1, 1),
            (0xe000_02be, 1, 1),
            (0xe000_02db, 1, 1),
        ] {
            script(Reply {
                message: message.clone(),
                output: [SERIAL, 0],
                status: code as i32,
                count,
                ..Reply::default()
            });
            let mut serial = 0;
            // SAFETY: The pointer covers the whole contiguous Packed allocation.
            // The script consumes the initialized prefix before returning.
            let result = unsafe { CLIENT.submit((&raw const packed).cast(), &mut serial) };
            check_calls(&["submit"]);
            assert_eq!(result as u32, expected);
            assert_eq!(serial, SERIAL);
        }
    }
}

fn waits() {
    for code in [0_u32, u32::MAX, 0xe000_02d6, 0xe000_02eb] {
        for count in 0..=2 {
            let timeout = if count == 0 { 0 } else { u32::MAX };
            for state in 0..=5 {
                script(Reply {
                    status: code as i32,
                    count,
                    timeout,
                    output: [state, SERIAL],
                    ..Reply::default()
                });
                let expected = match code {
                    0xe000_02d6 | 0xe000_02eb => (0, None),
                    0 if state < 5 && count == 2 => (state as u32, Some(SERIAL as u32)),
                    0 if state < 5 && count == 1 => (state as u32, Some(0)),
                    _ => (4, None),
                };
                let result = CLIENT.wait(SESSION, SERIAL, timeout);
                check_calls(&["wait"]);
                assert_eq!(result, expected);
                assert_eq!(result.1.unwrap_or(99), expected.1.unwrap_or(99));
                // Repeat with no caller duration slot.
                assert_eq!(CLIENT.wait(SESSION, SERIAL, timeout).0, expected.0);
                check_calls(&["wait"]);
            }
        }
    }
}

#[test]
fn scripted_v3d_decoder_client() {
    connections();
    capabilities();
    buffers();
    sessions();
    submissions();
    waits();
}
