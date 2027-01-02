//! Build-time SDK and wire checks from tests/hevc/{kern,software}_layout.c at b28ba54c.
//! The target compiler evaluates its own headers, including pthread initializers.
//! Only the shared fixed-width records are measured by the build host.
#![forbid(unsafe_code)]

#[path = "../src/kern_ffi/records.rs"]
mod records;
#[allow(
    dead_code,
    reason = "only the timing layouts and error code are SDK inputs"
)]
#[path = "../src/software.rs"]
mod software;

use records::{Caps, Job, Open};
use software::{Deadline, Time, Timing};
use std::mem::{align_of, offset_of, size_of};

fn check(expression: &str, expected: impl std::fmt::Display) {
    println!("_Static_assert(({expression}) == ({expected}), \"{expression}\");");
}

fn record(name: &str, bytes: usize, alignment: usize, fields: &[(&str, usize)]) {
    check(&format!("sizeof({name})"), bytes);
    check(&format!("_Alignof({name})"), alignment);
    for (field, offset) in fields {
        check(&format!("offsetof({name}, {field})"), offset);
    }
}

macro_rules! wire {
    ($name:literal, $ty:ty, $($field:ident),+ $(,)?) => {
        record($name, size_of::<$ty>(), align_of::<$ty>(), &[
            $((stringify!($field), offset_of!($ty, $field)),)+
        ]);
    };
}

fn kernel() {
    println!("#include \"drivers/video/hevc_uapi.h\"");
    println!("#include <IOKit/IOKitLib.h>");
    for (name, expected) in [
        ("kIOMapAnywhere", 1u32),
        ("kIOMapCopybackCache", 0x300),
        ("kIOReturnBusy", 0xe000_02d5),
        ("kIOReturnNoResources", 0xe000_02be),
        ("kIOReturnNoSpace", 0xe000_02db),
        ("kIOReturnTimeout", 0xe000_02d6),
        ("kIOReturnAborted", 0xe000_02eb),
    ] {
        check(&format!("(uint32_t){name}"), expected);
    }
    for (name, expected) in [
        ("MH_VERSION", 1),
        ("MH_SEL_QUERY", 32),
        ("MH_SEL_OPEN", 33),
        ("MH_SEL_SUBMIT", 34),
        ("MH_SEL_WAIT", 35),
        ("MH_SEL_CLOSE", 36),
        ("MH_MAX_FIFO", 8192),
        ("MH_PENDING", 0),
        ("MH_DONE", 1),
        ("MH_ERROR", 2),
        ("MH_TIMEOUT", 3),
        ("MH_DEAD", 4),
        ("sizeof(enum mh_state)", 4),
    ] {
        check(name, expected);
    }
    // Client and Buffer are private Rust records checked in records.rs.
    // kernel_test.rs checks Submission and the packed job's trailing FIFO.
    wire!(
        "struct mh_caps",
        Caps,
        version,
        available,
        max_width,
        max_height,
        max_luma,
        max_depth,
        max_sessions,
        reserved
    );
    wire!(
        "struct mh_open",
        Open,
        version,
        width,
        height,
        depth,
        frames,
        bitstreams,
        frame_bo,
        bitstream_bo
    );
    wire!(
        "struct mh_job",
        Job,
        version,
        session,
        bitstream,
        bitstream_bytes,
        fifo_entries,
        poc,
        config2,
        segments,
        ref_long,
        frame,
        write_motion,
        has_collocated,
        collocated,
        ref_count,
        log2_ctb,
        reserved,
        ref_frame,
        ref_poc
    );
}

fn videotoolbox() {
    println!("#include <VideoToolbox/VideoToolbox.h>");
    for (name, expected) in [
        (
            "kVTDecodeFrame_EnableAsynchronousDecompression",
            software::ASYNCHRONOUS as i32,
        ),
        (
            "kVTDecodeFrame_DoNotOutputFrame",
            software::DO_NOT_OUTPUT as i32,
        ),
        ("kVTVideoDecoderMalfunctionErr", software::MALFUNCTION),
        ("kCMTimeFlags_Valid", software::VALID as i32),
        (
            "kCMAttachmentMode_ShouldPropagate",
            software::SHOULD_PROPAGATE as i32,
        ),
        (
            "kCMBlockBufferCustomBlockSourceVersion",
            software::BLOCK_SOURCE_VERSION as i32,
        ),
        ("sizeof(CMItemCount)", 8),
        ("sizeof(VTDecodeInfoFlags)", 4),
        ("sizeof(OSStatus)", 4),
    ] {
        check(name, expected);
    }
    record(
        "CMTime",
        size_of::<Time>(),
        align_of::<Time>(),
        &[
            ("value", offset_of!(Time, value)),
            ("timescale", offset_of!(Time, scale)),
            ("flags", offset_of!(Time, flags)),
            ("epoch", offset_of!(Time, epoch)),
        ],
    );
    record(
        "CMSampleTimingInfo",
        size_of::<Timing>(),
        align_of::<Timing>(),
        &[
            ("duration", offset_of!(Timing, duration)),
            ("presentationTimeStamp", offset_of!(Timing, presentation)),
            ("decodeTimeStamp", offset_of!(Timing, decode)),
        ],
    );
    record(
        "VTDecompressionOutputCallbackRecord",
        16,
        4,
        &[
            ("decompressionOutputCallback", 0),
            ("decompressionOutputRefCon", 8),
        ],
    );
    record(
        "CMBlockBufferCustomBlockSource",
        28,
        4,
        &[
            ("version", 0),
            ("AllocateBlock", 4),
            ("FreeBlock", 12),
            ("refCon", 20),
        ],
    );
}

fn software() {
    for header in ["pthread.h", "sys/time.h", "time.h"] {
        println!("#include <{header}>");
    }
    println!("#ifdef __APPLE__");
    videotoolbox();
    println!("#endif");

    check("sizeof(pthread_t)", 8);
    for (name, bytes) in [
        ("pthread_mutex_t", 64),
        ("pthread_cond_t", 48),
        ("pthread_attr_t", 64),
    ] {
        check(
            &format!("sizeof({name}) <= {bytes} && _Alignof({name}) <= 8"),
            1,
        );
    }
    check("sizeof(struct timeval)", 16);
    check("offsetof(struct timeval, tv_sec)", 0);
    check("offsetof(struct timeval, tv_usec)", 8);
    check("sizeof(struct timespec)", size_of::<Deadline>());
    check(
        "offsetof(struct timespec, tv_sec)",
        offset_of!(Deadline, seconds),
    );
    check(
        "offsetof(struct timespec, tv_nsec)",
        offset_of!(Deadline, nanos),
    );

    // Select the target platform even when this tool runs on a different host.
    println!("#ifdef __APPLE__");
    check("sizeof(pthread_key_t)", 8);
    check("sizeof(suseconds_t)", 4);
    check("PTHREAD_CREATE_DETACHED", 2);
    check("QOS_CLASS_USER_INITIATED", 0x19);
    check("CLOCK_UPTIME_RAW", 8);
    println!("#else");
    check("sizeof(pthread_key_t)", 4);
    check("sizeof(suseconds_t)", 8);
    check("PTHREAD_CREATE_DETACHED", 1);
    check("CLOCK_MONOTONIC", 1);
    println!("#endif");

    // Keep a target-owned object for the byte comparison in software_test/framework.rs.
    println!("static const pthread_mutex_t initial = PTHREAD_MUTEX_INITIALIZER;");
    println!("__attribute__((visibility(\"hidden\")))");
    println!("const struct {{ const void *bytes; size_t length; }}");
    println!("software_mutex_initializer = {{ &initial, sizeof(initial) }};");
}

fn main() {
    println!("#include <stddef.h>");
    match std::env::args().nth(1).as_deref() {
        Some("kernel") => kernel(),
        Some("software") => software(),
        _ => panic!("expected kernel or software layout"),
    }
}
