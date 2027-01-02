//! Read the same aligned, generated AIR initializers as the Metal plug-in.
//! Check the kernel name and byte syntax at compile time so mistyped
//! generated input cannot turn into a different test module at runtime.

#[repr(align(4))]
struct Air<const N: usize>([u8; N]);

const fn start(header: &[u8], token: u8) -> usize {
    let mut i = 0;
    while header[i] != token {
        i += 1;
    }
    i + 1
}

const fn size(header: &[u8]) -> usize {
    let mut n = 0;
    let mut i = start(header, b'{');
    while header[i] != b'}' {
        if header[i] == b',' {
            n += 1;
        }
        i += 1;
    }
    n
}

const fn hex(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        _ => panic!("invalid AIR byte"),
    }
}

const fn decode<const N: usize>(header: &[u8], name: &core::ffi::CStr) -> Air<N> {
    let quoted = start(header, b'"');
    let mut i = 0;
    while i < name.to_bytes().len() {
        assert!(header[quoted + i] == name.to_bytes()[i]);
        i += 1;
    }
    assert!(header[quoted + i] == b'"');
    let mut bytes = [0; N];
    let mut n = 0;
    i = start(header, b'{');
    while header[i] != b'}' {
        if header[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        assert!(header[i] == b'0' && header[i + 1] == b'x' && header[i + 4] == b',');
        bytes[n] = (hex(header[i + 2]) << 4) | hex(header[i + 3]);
        n += 1;
        i += 5;
    }
    assert!(n == N);
    Air(bytes)
}

macro_rules! kernel {
    ($kernel:ident, $header:literal, $name:literal) => {
        pub(super) fn $kernel() -> (&'static core::ffi::CStr, &'static [u8]) {
            const HEADER: &[u8] =
                include_bytes!(concat!("../../../../graphics/compiler/", $header));
            static MODULE: Air<{ size(HEADER) }> = decode(HEADER, $name);
            ($name, &MODULE.0)
        }
    };
}

kernel!(fill, "mfcs_fill_buffer_air.h", c"pectin_fill_buffer");
kernel!(copy, "mfcs_copy_bytes_air.h", c"pectin_copy_bytes");
kernel!(mip, "mfcs_mip_air.h", c"pectin_generate_mip");
kernel!(mip3d, "mfcs_mip3d_air.h", c"pectin_generate_mip3d");
