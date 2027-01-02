//! Emit the public diagnostic ioctl header from the driver layout.
#![forbid(unsafe_code)]

#[path = "../src/link_ffi/station/debug/layout.rs"]
mod layout;

fn codes(entries: &[(&str, u32)]) {
    println!("\nenum {{");
    for (index, (name, number)) in entries.iter().enumerate() {
        assert_eq!(*number as usize, index);
        println!("    WIFI_DEBUG_{name},");
    }
    println!("}};");
}

fn main() {
    println!("#pragma once\n\n#include <stdint.h>\n");
    println!("#define WIFI_DEBUG_IFNAME \"{}\"", layout::IFNAME);
    println!("#define WIFI_DEBUG_VERSION {}", layout::VERSION);
    println!("#define WIFI_DEBUG_IOCTL_INDEX {}", layout::IOCTL_INDEX);
    println!(
        "#define WIFI_DEBUG_DATA_MAX {}",
        layout::WIFI_DEBUG_DATA_MAX
    );
    codes(layout::OPERATIONS);
    codes(layout::STATES);
    println!("\nstruct wifi_debug_request {{");
    for (name, field, array) in layout::FIELDS {
        let ty = match *field {
            "c_char" => "char",
            "u8" => "uint8_t",
            "u16" => "uint16_t",
            "i16" => "int16_t",
            "u32" => "uint32_t",
            other => panic!("unknown request field type {other}"),
        };
        let comment = match *name {
            "bssid" => " /* CONNECT filter (zero = any); STATUS selected BSSID. */",
            "association_generation" => {
                " /* STATUS snapshot; echoed by EAPOL/key/authorize requests. */"
            }
            _ => "",
        };
        println!("    {ty} {name}{array};{comment}");
    }
    println!("}};");
}
