//! AIR reflection trees, metadata bounds, function selection and diagnostics
//! from tests/graphics/reflect/metadata.c.
#![forbid(unsafe_code)]

use super::scripted::{Metadata, NONE, Stages};
use crate::reflect::compare;
use std::ffi::CString;

#[test]
fn reflection() {
    let m = Metadata::default();
    let mut stages = Stages::default();
    m.with(stages, || {
        for capacity in 0..=64 {
            assert!(!compare(b"", None, capacity));
            assert!(!compare(b"air", Some(c"missing"), capacity));
        }
    });

    let texel = m.text(c"array<depth2d_ms_array<float, sample>, 3>");
    let texture = m.list(&[
        m.integer(1),
        m.text(c"air.texture"),
        m.text(c"air.location_index"),
        m.integer(11),
        m.integer(3),
        m.text(c"air.write"),
        m.text(c"air.arg_type_name"),
        texel,
    ]);
    let sampler = m.list(&[
        m.integer(2),
        m.text(c"air.sampler"),
        m.text(c"air.location_index"),
        m.integer(14),
        m.integer(1),
        m.text(c"air.arg_unused"),
        m.text(c"air.arg_name"),
        m.text(c"air.write"),
    ]);
    let numeric = m.text(c"packed_half4x3");
    let small = m.list(&[
        m.integer(0),
        m.integer(16),
        m.integer(3),
        numeric,
        m.text(c"matrix"),
    ]);
    let pointer = m.list(&[
        m.integer(3),
        m.text(c"air.buffer"),
        m.text(c"air.location_index"),
        m.integer(15),
        m.integer(1),
        m.text(c"air.address_space"),
        m.integer(2),
        m.text(c"air.arg_type_size"),
        m.integer(48),
        m.text(c"air.struct_type_info"),
        small,
        m.text(c"air.arg_type_name"),
        m.text(c"Matrices"),
    ]);
    let field_values = [
        m.text(c"air.struct_type_info"),
        small,
        m.integer(0),
        m.integer(48),
        m.integer(2),
        m.text(c"Set"),
        m.text(c"sets"),
        m.text(c"air.indirect_argument"),
        m.integer(5),
        m.integer(96),
        m.integer(8),
        m.integer(0),
        m.text(c"texture"),
        m.text(c"images"),
        m.text(c"air.indirect_argument"),
        texture,
        m.integer(104),
        m.integer(8),
        m.integer(0),
        m.text(c"sampler"),
        m.text(c"filter"),
        m.text(c"air.indirect_argument"),
        sampler,
        m.integer(112),
        m.integer(8),
        m.integer(0),
        m.text(c"Matrices"),
        m.text(c"ptr"),
        m.text(c"air.indirect_argument"),
        pointer,
    ];
    let fields = m.list(&field_values);
    let args = m.list(&[
        m.integer(0),
        m.text(c"air.indirect_buffer"),
        m.text(c"air.struct_type_info"),
        fields,
        m.text(c"air.read_write"),
        m.text(c"air.arg_name"),
        m.text(c"args"),
        m.text(c"air.arg_type_name"),
        m.text(c"Args"),
        m.text(c"air.arg_type_align_size"),
        m.integer(16),
    ]);
    let group = m.list(&[
        m.integer(4),
        m.text(c"air.buffer"),
        m.text(c"air.address_space"),
        m.integer(3),
    ]);
    let constant = m.list(&[
        m.integer(5),
        m.text(c"air.constant"),
        m.text(c"air.arg_type_name"),
        numeric,
    ]);
    let attr = m.list(&[
        m.integer(6),
        m.text(c"air.vertex_input"),
        m.text(c"air.location_index"),
        m.integer(31),
    ]);
    let invalid = m.list(&[
        m.integer(7),
        m.text(c"air.vertex_input"),
        m.text(c"air.location_index"),
        m.integer(32),
    ]);
    let inputs = m.list(&[args, group, texture, sampler, constant, attr, invalid, NONE]);
    let expression = m.expression(m.function(c"draw"));
    let draw = m.list(&[expression, NONE, inputs]);
    stages.vertex = m.list(&[m.list(&[m.function(c"empty"), NONE, m.integer(0)]), draw]);
    stages.fragment = m.list(&[
        m.list(&[m.integer(0), NONE, inputs]),
        m.list(&[m.function(c"shade"), NONE, inputs]),
    ]);
    m.with(stages, || {
        assert!(compare(b"air", None, 128));
        assert!(compare(b"air", Some(c"shade"), 128));
        assert!(!compare(b"air", Some(c"draw2"), 128));
    });
    stages.kernel = m.list(&[draw]);
    m.with(stages, || assert!(compare(b"air", Some(c"other"), 128)));

    let check_draw = || m.with(stages, || assert!(compare(b"air", Some(c"draw"), 128)));
    for number in [
        "float", "half", "int", "uint", "short", "ushort", "char", "uchar", "bool", "long",
        "ulong", "bfloat", "invalid",
    ] {
        for suffix in ["", "2", "3", "4", "5", "2x2", "3x4", "4x2", "2x5", "4x3x2"] {
            let name = CString::new(format!("{number}{suffix}")).unwrap();
            m.set_text(numeric, &name);
            check_draw();
        }
    }
    m.set_text(numeric, c"packed_uint3");
    for dimension in [
        "1d",
        "1d_array",
        "2d",
        "2d_array",
        "2d_ms",
        "cube",
        "cube_array",
        "3d",
        "2d_ms_array",
        "_buffer",
        "unknown",
    ] {
        let name = CString::new(format!("texture{dimension}<half, sample>")).unwrap();
        m.set_text(texel, &name);
        check_draw();
    }

    // Only the function and input records are capped at 64 operands. The
    // unbounded input list also leads to a cycle at the struct depth limit.
    let mut record = [NONE; 66];
    record[0] = m.integer(0);
    record[1] = m.text(c"air.buffer");
    record[63] = m.text(c"air.arg_unused");
    record[64] = m.text(c"air.arg_name");
    record[65] = m.text(c"ignored");
    let mut many = [NONE; 70];
    many[0] = m.list(&record);
    many[1] = args;
    many[69] = constant;
    m.set_operand(draw, 2, m.list(&many));
    m.set_operand(fields, 1, fields);
    check_draw();
    m.set_list(fields, &field_values[..field_values.len() - 1]);
    check_draw();
}
