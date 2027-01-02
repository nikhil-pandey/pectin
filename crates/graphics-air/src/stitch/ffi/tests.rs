//! Synthetic AIR from tests/graphics/reflect/stitch_parity.c at d70ea55f.
//! The expected type numbers and records come from the original Metal
//! format, independently of the Rust type tables and record builder.

#[path = "tests/metadata.rs"]
mod metadata;
#[path = "tests/reply.rs"]
mod reply;

use super::{RawConstant, RawDeclaration, constants, free, read_declarations, resolve, stitch};
use core::ffi::CStr;
use core::ptr::null;
use metadata::{Id, Metadata, NONE};
use reply::Reply;

const SCALARS: &[(&str, &CStr, u32, u32)] = &[
    ("float", c"air.float_type", 3, 4),
    ("half", c"air.half_type", 16, 2),
    ("int", c"air.int_type", 29, 4),
    ("uint", c"air.uint_type", 33, 4),
    ("short", c"air.short_type", 37, 2),
    ("ushort", c"air.ushort_type", 41, 2),
    ("char", c"air.char_type", 45, 1),
    ("uchar", c"air.uchar_type", 49, 1),
    ("bool", c"air.bool_type", 53, 1),
    ("long", c"air.long_type", 81, 8),
    ("ulong", c"air.ulong_type", 85, 8),
    ("bfloat", c"air.bfloat_type", 121, 2),
];

const TEXTURES: &[(&CStr, u32)] = &[
    (c"air.texture_1d_type", 0),
    (c"air.texture_1d_array_type", 1),
    (c"air.texture_2d_type", 2),
    (c"air.texture_2d_array_type", 3),
    (c"air.texture_2d_ms_type", 4),
    (c"air.texture_cube_type", 5),
    (c"air.texture_cube_array_type", 6),
    (c"air.texture_3d_type", 7),
    (c"air.texture_2d_ms_array_type", 8),
    (c"air.texture_buffer_1d_type", 9),
    (c"air.depth_2d_type", 0x10002),
    (c"air.depth_2d_array_type", 0x10003),
    (c"air.depth_2d_ms_type", 0x10004),
    (c"air.depth_cube_type", 0x10005),
    (c"air.depth_cube_array_type", 0x10006),
    (c"air.depth_2d_ms_array_type", 0x10008),
];

fn diagnostic(text: &str, capacity: usize, fill: u8) -> [u8; 192] {
    let mut expected = [fill; 192];
    if capacity != 0 {
        let length = text.len().min(capacity - 1);
        expected[..length].copy_from_slice(&text.as_bytes()[..length]);
        expected[length] = 0;
    }
    expected
}

fn check_reply(
    md: &Metadata,
    visible: Id,
    input: &[u8],
    name: Option<&CStr>,
    capacity: usize,
    expected: Result<Reply, &str>,
) {
    md.with(visible, NONE, || {
        let mut error = [0x5a_u8; 192];
        let mut output = error.as_mut_ptr().cast();
        let mut length = 1;
        assert!(capacity <= error.len());
        // SAFETY: All inputs live across the parse. The two output slots and
        // diagnostic bytes are separate and writable, including on failure.
        let rc = unsafe {
            stitch(
                input.as_ptr().cast(),
                input.len(),
                name.map_or(null(), CStr::as_ptr),
                &mut output,
                &mut length,
                error.as_mut_ptr().cast(),
                capacity,
            )
        };
        match expected {
            Err(reason) => {
                assert_eq!(rc, -1);
                assert!(output.is_null());
                assert_eq!(length, 0);
                assert_eq!(error, diagnostic(reason, capacity, 0x5a));
            }
            Ok(reply) => {
                assert_eq!(rc, 0);
                assert!(!output.is_null());
                assert_ne!(length, 0);
                assert_eq!(error, diagnostic("", capacity, 0x5a));
                // SAFETY: On success the caller owns exactly length initialized
                // bytes. Finish reading the complete response before freeing it.
                unsafe {
                    reply.check(core::slice::from_raw_parts(output.cast(), length));
                    free(output);
                }
            }
        }
    });
}

fn stitching() {
    let m = Metadata::default();
    check_reply(
        &m,
        NONE,
        b"",
        None,
        192,
        Err("stitching reflection: the function's AIR is not readable bitcode"),
    );
    check_reply(
        &m,
        NONE,
        b"air",
        None,
        192,
        Err("stitching reflection: no !air.visible metadata (not a stitchable function)"),
    );

    let scalar_tag = m.text(c"air.float_type");
    let scalar = m.list(&[scalar_tag, m.integer(4), m.integer(4)]);
    let vector_tag = m.text(c"air.vector_type");
    let width = m.integer(3);
    let vector = m.list(&[
        vector_tag,
        m.integer(16),
        m.integer(16),
        NONE,
        scalar,
        width,
    ]);
    let matrix = m.list(&[
        m.text(c"air.matrix_type"),
        m.integer(48),
        m.integer(16),
        NONE,
        scalar,
        m.integer(3),
        m.integer(4),
    ]);
    let kind = m.text(c"air.depth_2d_type");
    let access = m.text(c"sample");
    let texture = m.list(&[kind, NONE, NONE, NONE, scalar, access]);
    let array = m.list(&[
        m.text(c"air.array_type"),
        m.integer(24),
        m.integer(8),
        NONE,
        texture,
        m.integer(3),
    ]);
    let field = m.list(&[
        m.text(c"air.record_field"),
        m.integer(0),
        NONE,
        matrix,
        m.text(c"axes"),
    ]);
    let fields = m.list(&[field]);
    let record = m.list(&[
        m.text(c"air.struct_type"),
        m.integer(48),
        m.integer(16),
        NONE,
        m.text(c"Frame"),
        fields,
    ]);
    let frame = m.list(&[
        m.text(c"air.record_field"),
        m.integer(16),
        NONE,
        record,
        m.text(c"frame"),
    ]);
    let space = m.list(&[m.text(c"air.address_space"), m.integer(2)]);
    let outer = m.list(&[
        m.text(c"air.struct_type"),
        m.integer(64),
        m.integer(16),
        m.list(&[space]),
        m.text(c"World"),
        m.list(&[frame]),
    ]);
    let pointer_tag = m.text(c"air.pointer_type");
    let pointer = m.list(&[pointer_tag, m.integer(8), m.integer(8), NONE, outer]);
    let ty = |value| m.list(&[m.text(c"air.stitching_type"), value]);
    let parameter =
        |value, name| m.list(&[m.text(c"air.stitching_argument"), ty(value), m.text(name)]);
    let info_tag = m.text(c"air.stitching_info");
    let info = m.list(&[
        info_tag,
        ty(vector),
        parameter(pointer, c"world"),
        parameter(texture, c"image"),
        parameter(array, c"images"),
        parameter(m.list(&[m.text(c"air.sampler_type")]), c"s"),
        parameter(m.list(&[m.text(c"air.array_of_type")]), c"a"),
    ]);
    let call = m.list(&[m.function(c"shade"), NONE, info]);
    let other = m.list(&[m.function(c"other"), m.list(&[info_tag, NONE])]);
    let both = m.list(&[call, other]);
    let shade = m.list(&[call]);
    let initial = || {
        Ok(Reply::Textures {
            kind: 0x10002,
            access: 0,
        })
    };
    check_reply(
        &m,
        both,
        b"air",
        None,
        192,
        Err("stitching reflection: 2 stitchable functions, none named"),
    );
    check_reply(&m, both, b"air", Some(c"other"), 192, Ok(Reply::Void));
    check_reply(&m, both, b"air", Some(c"shade"), 192, initial());
    check_reply(
        &m,
        shade,
        b"air",
        Some(c"missing"),
        192,
        Err("stitching reflection: no air.stitching_info for missing"),
    );
    check_reply(&m, shade, b"air", None, 192, initial());

    for &(tag, value) in TEXTURES {
        m.set_text(kind, tag);
        for (name, code) in [
            (c"sample", 0),
            (c"read", 0),
            (c"read_write", 1),
            (c"write", 2),
        ] {
            m.set_text(access, name);
            check_reply(
                &m,
                shade,
                b"air",
                None,
                192,
                Ok(Reply::Textures {
                    kind: value,
                    access: code,
                }),
            );
        }
        m.set_text(access, c"bad");
        check_reply(
            &m,
            shade,
            b"air",
            None,
            192,
            Err("stitching reflection: texture access \"bad\""),
        );
    }
    m.set_text(access, c"sample");
    m.set_operand(array, 4, record);
    m.set_text(vector_tag, c"air.packed_vector_type");
    m.set_text(pointer_tag, c"air.lvalue_reference_type");
    for &(name, tag, _, _) in SCALARS {
        m.set_text(scalar_tag, tag);
        let error = format!("stitching reflection: unsupported matrix type (air.{name}_type 3x4)");
        let expected = match name {
            "float" | "half" => Ok(Reply::Structs {
                half: name == "half",
                fields: 1,
            }),
            _ => Err(error.as_str()),
        };
        check_reply(&m, shade, b"air", None, 192, expected);
    }

    m.set_text(scalar_tag, c"air.float_type");
    m.set_integer(width, -2);
    for capacity in 0..=100 {
        check_reply(
            &m,
            shade,
            b"air",
            None,
            capacity,
            Err("stitching reflection: unsupported vector type (air.float_type x -2)"),
        );
    }
    m.set_integer(width, 4);
    m.set_operand(field, 3, outer);
    check_reply(
        &m,
        shade,
        b"air",
        None,
        192,
        Err("stitching reflection: structs nested too deeply"),
    );
    m.set_operand(field, 3, matrix);
    let mut many = [field; 65];
    m.set_list(fields, &many);
    check_reply(
        &m,
        shade,
        b"air",
        None,
        192,
        Err("stitching reflection: struct Frame has too many members"),
    );
    m.set_list(fields, &many[..64]);
    check_reply(
        &m,
        shade,
        b"air",
        None,
        192,
        Ok(Reply::Structs {
            half: false,
            fields: 64,
        }),
    );
    many[0] = info_tag;
    m.set_list(info, &many);
    check_reply(
        &m,
        shade,
        b"air",
        None,
        192,
        Err("stitching reflection: too many arguments"),
    );
}

const UNTOUCHED: RawDeclaration = RawDeclaration {
    name: [0x5a; 64],
    index: 0x5a5a5a5a,
    data_type: 0x5a5a5a5a,
    size: 0x5a5a5a5a,
    required: 0x5a5a5a5a,
};

fn declaration(
    name: &CStr,
    index: u32,
    data_type: u32,
    size: u32,
    required: i32,
) -> RawDeclaration {
    let mut field = UNTOUCHED.name;
    let bytes = name.to_bytes_with_nul();
    field[..bytes.len()].copy_from_slice(bytes);
    RawDeclaration {
        name: field,
        index,
        data_type,
        size,
        required,
    }
}

fn declarations(
    md: &Metadata,
    records: Id,
    input: &[u8],
    max: i32,
    count: i32,
    written: &[RawDeclaration],
    error: &str,
) {
    md.with(NONE, records, || {
        let mut actual = [UNTOUCHED; 4];
        let mut message = [0_u8; 192];
        assert!(max <= 4);
        // SAFETY: Both outputs are separate from the readable bitcode.
        // A nonpositive limit permits no writes to the declaration array.
        let rc = unsafe {
            read_declarations(
                input.as_ptr().cast(),
                input.len(),
                actual.as_mut_ptr(),
                max,
                message.as_mut_ptr().cast(),
                message.len(),
            )
        };
        let mut expected = [UNTOUCHED; 4];
        expected[..written.len()].copy_from_slice(written);
        assert_eq!(rc, count);
        assert_eq!(actual, expected);
        assert_eq!(message, diagnostic(error, 192, 0));
    });
}

enum Writes {
    None,
    Mode,
    Both([u32; 3]),
}

fn resolution(
    md: &Metadata,
    records: Id,
    count: usize,
    last: Option<&[u32]>,
    writes: Writes,
    error: &str,
) {
    md.with(NONE, records, || {
        let data = [1_u32, 2, 3, 4];
        let values = [
            RawConstant {
                name: c"other".as_ptr(),
                index: 127,
                data_type: 0,
                size: 0,
                bytes: null(),
            },
            RawConstant {
                name: c"".as_ptr(),
                index: 2,
                data_type: 33,
                size: 4,
                bytes: data.as_ptr().cast(),
            },
            RawConstant {
                name: c"tint".as_ptr(),
                index: -1,
                data_type: 5,
                size: 12,
                bytes: data.as_ptr().cast(),
            },
            RawConstant {
                name: null(),
                index: 127,
                data_type: 5,
                size: last.map_or(12, |v| size_of_val(v) as u32),
                bytes: last.map_or(null(), |v| v.as_ptr().cast()),
            },
        ];
        assert!(count <= values.len());
        let input = if count == 0 { null() } else { values.as_ptr() };
        let mut set = [0x5a5a5a5a5a5a5a5a; 2];
        let mut payloads = [[0x5a_u8; 16]; 128];
        let mut message = [0x5a_u8; 192];
        // SAFETY: The input records borrow live names and the stated number
        // of initialized bytes, except for deliberately null payloads.
        // Every output region is disjoint and remains writable throughout.
        let rc = unsafe {
            resolve(
                (b"air".as_ptr().cast(), 3),
                input,
                count as i32,
                &mut set,
                (&raw mut payloads).cast(),
                message.as_mut_ptr().cast(),
                message.len(),
            )
        };
        let mut expected = [[0x5a_u8; 16]; 128];
        if !matches!(writes, Writes::None) {
            expected[2] = [0; 16];
            expected[2][..4].copy_from_slice(&1_u32.to_ne_bytes());
        }
        if let Writes::Both(words) = writes {
            expected[127] = [0; 16];
            for (word, destination) in words.iter().zip(expected[127].as_chunks_mut::<4>().0) {
                destination.copy_from_slice(&word.to_ne_bytes());
            }
        }
        assert_eq!(rc, if error.is_empty() { 0 } else { -1 });
        let expected_set = if count != 0 && error.is_empty() {
            [4, 1 << 63]
        } else {
            [0, 0]
        };
        assert_eq!(set, expected_set);
        assert_eq!(payloads, expected);
        assert_eq!(
            message,
            diagnostic(error, if count == 0 { 0 } else { 192 }, 0x5a)
        );
    });
}

fn constants() {
    // The deleted nullable name wrapper treated a missing type as unknown.
    assert_eq!(constants::constant_type(b""), (0, 0));
    let mut sizes = [0; 140];
    for &(name, _, base, bytes) in SCALARS {
        for (suffix, width) in [
            ("", 1),
            ("1", 0),
            ("2", 2),
            ("3", 3),
            ("4", 4),
            ("5", 0),
            ("2x2", 0),
        ] {
            let spelling = format!("{name}{suffix}");
            let expected = if width == 0 {
                (0, 0)
            } else {
                (base + width - 1, bytes * width)
            };
            assert_eq!(constants::constant_type(spelling.as_bytes()), expected);
            sizes[expected.0 as usize] = expected.1;
        }
    }
    for (dt, expected) in sizes.into_iter().enumerate() {
        assert_eq!(constants::type_size(dt as u32), expected);
    }

    let m = Metadata::default();
    declarations(
        &m,
        NONE,
        b"",
        4,
        -1,
        &[],
        "function constants: the AIR is not readable bitcode",
    );
    declarations(&m, NONE, b"air", 4, 0, &[], "");
    let index = m.integer(127);
    let tint_node = m.list(&[
        NONE,
        m.text(c"float3"),
        m.text(c"tint"),
        index,
        m.integer(-1),
    ]);
    let mode_type = m.text(c"uint");
    let mode_name = m.text(c"mode");
    let mode_index = m.integer(2);
    let mode = m.list(&[NONE, mode_type, mode_name, mode_index]);
    let records = m.list(&[tint_node, mode]);
    let expected = [
        declaration(c"tint", 127, 5, 12, 1),
        declaration(c"mode", 2, 33, 4, 0),
    ];
    for max in -1_i32..=4 {
        declarations(
            &m,
            records,
            b"air",
            max,
            2,
            &expected[..max.clamp(0, 2) as usize],
            "",
        );
    }

    let full = Some(&[2, 3, 4][..]);
    let first = || Writes::Both([1, 2, 3]);
    resolution(&m, records, 0, full, Writes::None, "");
    resolution(
        &m,
        records,
        2,
        full,
        Writes::Mode,
        "required function constant tint has no value",
    );
    resolution(&m, records, 3, full, first(), "");
    resolution(&m, records, 4, full, Writes::Both([2, 3, 4]), "");
    resolution(
        &m,
        records,
        4,
        Some(&[2, 3]),
        first(),
        "function constant tint is MTLDataType 5 (12 bytes), given 5 (8 bytes)",
    );
    let mismatch = "function constant tint is MTLDataType 5 (12 bytes), given 5 (12 bytes)";
    resolution(&m, records, 4, None, first(), mismatch);
    m.set_integer(index, 128);
    resolution(&m, records, 3, None, Writes::Mode, mismatch);

    let tint = declaration(c"tint", 128, 5, 12, 1);
    m.set_integer(mode_index, -1);
    declarations(
        &m,
        records,
        b"air",
        4,
        -1,
        &[tint],
        "function constants: malformed !air.function_constants entry",
    );
    m.set_integer(mode_index, 2);
    m.set_text(mode_type, c"invalid");
    declarations(
        &m,
        records,
        b"air",
        4,
        -1,
        &[tint],
        "function constants: mode has unsupported type invalid",
    );
    m.set_text(mode_type, c"int");
    m.set_text(
        mode_name,
        c"abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabc",
    );
    declarations(
        &m,
        records,
        b"air",
        4,
        -1,
        &[tint],
        "function constants: name abcdefghijklmnopqrstuvwxyz0123456789ABCD... too long",
    );
    let repeated = m.list(&[tint_node; 129]);
    declarations(&m, repeated, b"air", 4, 129, &[tint; 4], "");
    resolution(
        &m,
        repeated,
        1,
        None,
        Writes::None,
        "function constants: 129 declared (128 handled)",
    );
}

pub(super) fn run() {
    stitching();
    constants();
}
