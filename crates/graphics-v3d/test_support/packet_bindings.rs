//! Generate host comparison records for the pinned Mesa 26.3.2 packers.
//! The header is the filtered output of src/broadcom/cle/gen_pack_header.py.
//! Require its exact field syntax and check all offsets in both languages.

#![forbid(unsafe_code)]

use std::fmt::Write;
use std::{env, fs};

fn rust_name(packet: &str) -> String {
    let mut name = String::new();
    for part in packet.split('_') {
        let (first, rest) = part.split_at(1);
        name.push_str(first);
        name.push_str(&rest.to_ascii_lowercase());
    }
    name
}

fn main() {
    let mut args = env::args_os().skip(1);
    let header = fs::read_to_string(args.next().unwrap()).unwrap();
    let rust_path = args.next().unwrap();
    let native_path = args.next().unwrap();
    assert!(args.next().is_none());

    let mut rust = String::new();
    let mut native = String::new();
    let mut lines = header.lines();
    let mut opcode = None;
    let mut sub_id = None;
    while let Some(line) = lines.next() {
        // The instruction header initializes the opcode, and for render
        // target commands a sub-ID. Non-instruction records start at zero.
        if let Some(init) = line.trim_start().strip_prefix('.') {
            let (field, value) = init.split_once('=').unwrap();
            let value = value
                .trim()
                .trim_end_matches(['\\', ' ', ','])
                .parse::<u32>()
                .unwrap();
            match field.trim() {
                "opcode" => opcode = Some(value),
                "sub_id" => sub_id = Some(value),
                _ => panic!("unexpected packet initializer {line}"),
            }
            continue;
        }
        let Some(packet) = line.strip_prefix("struct V3D71_") else {
            continue;
        };
        let packet = packet.strip_suffix(" {").unwrap();
        let mut fields = String::new();
        let mut size = 0usize;
        let mut align = 1;
        for field in lines.by_ref() {
            if field == "};" {
                break;
            }
            if field.starts_with('#') || field.is_empty() {
                continue;
            }
            let (ctype, name) = field
                .trim()
                .strip_suffix(';')
                .unwrap()
                .rsplit_once(' ')
                .unwrap();
            let (ty, width, zero) = match ctype.trim_end() {
                "bool" => ("bool", 1, "false"),
                "float" => ("f32", 4, "0.0"),
                "int32_t" => ("i32", 4, "0"),
                "uint32_t" | "__gen_address_type" => ("u32", 4, "0"),
                "uint64_t" => ("u64", 8, "0"),
                ty if ty.starts_with("enum V3D71_") => ("u32", 4, "0"),
                _ => panic!("unexpected packet field {field}"),
            };
            let default = match name {
                "opcode" => opcode.take().unwrap().to_string(),
                "sub_id" => sub_id.take().unwrap().to_string(),
                _ => zero.to_string(),
            };
            size = size.next_multiple_of(width);
            writeln!(native, "FIELD(V3D71_{packet}, {name}, {size});").unwrap();
            let name = if name == "type" { "r#type" } else { name };
            writeln!(fields, "    {name}: {ty} = {default}, {size};").unwrap();
            size += width;
            align = align.max(width);
        }
        assert!(opcode.is_none() && sub_id.is_none());
        size = size.next_multiple_of(align);
        let length = format!("#define V3D71_{packet}_length ");
        let length = lines.find_map(|line| line.strip_prefix(&length)).unwrap();
        let bytes = length.trim().parse::<usize>().unwrap();
        let name = rust_name(packet);
        writeln!(native, "LAYOUT(V3D71_{packet}, {size}, {align});").unwrap();
        writeln!(native, "PACK({packet}, {bytes})").unwrap();
        writeln!(
            rust,
            "packet!({name}, {packet}, {bytes}, {size}, {align};\n{fields});"
        )
        .unwrap();
    }
    assert!(!rust.is_empty());
    fs::write(rust_path, rust).unwrap();
    fs::write(native_path, native).unwrap();
}
