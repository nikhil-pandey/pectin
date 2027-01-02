//! Read Mesa's generated V3D 7.1 records independently of the Rust encoder.
//! Offsets refer to the unpacked C fields checked by native/decoder_abi.c,
//! not to the on-wire bit locations.
use core::ffi::c_void;
use core::mem::MaybeUninit;

type Unpack = unsafe extern "C" fn(*const u8, *mut c_void);

// SAFETY: Each address belongs to a generated V3D71_*_unpack inline function.
// Mesa borrows the full packet and exclusively writes one native record.
unsafe extern "C" {
    static pectin_unpack_shader: Unpack;
    static pectin_unpack_shader_gs: Unpack;
    static pectin_unpack_tiles: Unpack;
    static pectin_unpack_config: Unpack;
    static pectin_unpack_depth: Unpack;
    static pectin_unpack_branch: Unpack;
    static pectin_unpack_layers: Unpack;
    static pectin_unpack_binning: Unpack;
    static pectin_unpack_rendering: Unpack;
    static pectin_unpack_supertile: Unpack;
    static pectin_unpack_load: Unpack;
    static pectin_unpack_store: Unpack;
    static pectin_unpack_stages: Unpack;
    static pectin_unpack_attribute: Unpack;
    static pectin_unpack_geometry: Unpack;
    static pectin_unpack_common: Unpack;
    static pectin_unpack_params: Unpack;
    static pectin_unpack_sampler: Unpack;
    static pectin_unpack_texture: Unpack;
}

enum Field {
    Word(usize),
    Flag(usize),
    Zero,
}

use Field::{Flag, Word, Zero};

/// # Safety
/// Lend a complete packet to its generated unpacker. Select only fields
/// written by that unpacker with the byte widths checked in decoder_abi.c.
unsafe fn decode<const N: usize>(data: *const u8, unpack: Unpack, fields: [Field; N]) -> [u32; N] {
    let mut record = MaybeUninit::<[u32; 24]>::uninit();
    // SAFETY: The native checks bound each record by 96 bytes at four-byte
    // alignment. Read the selected fields only. Loading floats as words
    // preserves their exact bit patterns, including NaN payloads.
    unsafe {
        unpack(data, record.as_mut_ptr().cast());
        let base = record.as_ptr().cast::<u8>();
        fields.map(|field| match field {
            Word(offset) => base.add(offset).cast::<u32>().read_unaligned(),
            Flag(offset) => u32::from(*base.add(offset)),
            Zero => 0,
        })
    }
}

/// # Safety
/// Supply a complete packet for the selected opcode. RCL validation also
/// passes the first nine bytes as a common rendering configuration.
pub(super) unsafe fn packet(data: *const u8, opcode: u8) -> [u32; 4] {
    // SAFETY: The caller checked the packet extent. Each opcode and field
    // below matches the generated header checked by the adapter.
    unsafe {
        match opcode {
            17 => decode(data, pectin_unpack_branch, [Word(4), Zero, Zero, Zero]),
            20 => decode(data, pectin_unpack_tiles, [Word(4), Word(8), Zero, Zero]),
            29 => decode(data, pectin_unpack_store, [Word(4), Word(40), Zero, Zero]),
            30 => decode(data, pectin_unpack_load, [Word(4), Zero, Zero, Zero]),
            64 => decode(data, pectin_unpack_shader, [Word(4), Word(8), Zero, Zero]),
            66 => decode(
                data,
                pectin_unpack_shader_gs,
                [Word(4), Word(8), Zero, Zero],
            ),
            93 => decode(data, pectin_unpack_depth, [Word(4), Word(8), Zero, Zero]),
            96 => decode(data, pectin_unpack_config, [Flag(28), Zero, Zero, Zero]),
            119 => decode(data, pectin_unpack_layers, [Word(4), Zero, Zero, Zero]),
            // Width and height, then the two log2 tile dimensions.
            120 => decode(
                data,
                pectin_unpack_binning,
                [Word(8), Word(4), Word(16), Word(12)],
            ),
            121 => decode(
                data,
                pectin_unpack_rendering,
                [Word(40), Word(36), Word(12), Word(8)],
            ),
            122 => decode(
                data,
                pectin_unpack_supertile,
                [Word(24), Word(20), Zero, Zero],
            ),
            _ => [0; 4],
        }
    }
}

/// Select the buffer, format, address, memory layout, stride and decimation
/// from Mesa's unpacked depth or stencil transfer.
///
/// # Safety
/// Supply one complete 13-byte store or load packet of the requested kind.
#[cfg(all(feature = "compiler-test", feature = "hosted"))]
pub unsafe fn depth_transfer(data: *const u8, store: bool) -> [u32; 6] {
    // SAFETY: The fixture checked the opcode and length. The two records
    // share the format, address, stride and decimation field offsets.
    unsafe {
        if store {
            decode(
                data,
                pectin_unpack_store,
                [Word(40), Word(20), Word(4), Word(36), Word(12), Word(24)],
            )
        } else {
            decode(
                data,
                pectin_unpack_load,
                [Word(36), Word(20), Word(4), Word(32), Word(12), Word(24)],
            )
        }
    }
}

/// # Safety
/// Supply a complete 32-byte shader state record.
pub(super) unsafe fn shaders(data: *const u8) -> [u32; 6] {
    // SAFETY: The record has code and uniform addresses for each of the
    // coordinate, vertex and fragment stages, returned in execution order.
    unsafe {
        decode(
            data,
            pectin_unpack_stages,
            [Word(80), Word(88), Word(68), Word(76), Word(56), Word(64)],
        )
    }
}

/// # Safety
/// Supply a complete 16-byte attribute record.
pub(super) unsafe fn attribute(data: *const u8) -> u32 {
    // SAFETY: The first native field is the attribute address.
    unsafe { decode(data, pectin_unpack_attribute, [Word(0)])[0] }
}

/// # Safety
/// Supply 36 consecutive bytes of geometry state and parameters.
pub(super) unsafe fn geometry(data: *const u8) -> [u32; 8] {
    // SAFETY: The four generated records consume 16 + 4 + 8 + 8 bytes.
    // Both bin and render parameters carry an output segment size.
    unsafe {
        let [bin_code, bin_uniforms, render_code, render_uniforms] = decode(
            data,
            pectin_unpack_geometry,
            [Word(0), Word(8), Word(12), Word(20)],
        );
        let [format, instances] = decode(data.add(16), pectin_unpack_common, [Word(20), Word(24)]);
        let [bin] = decode(data.add(20), pectin_unpack_params, [Word(24)]);
        let [render] = decode(data.add(28), pectin_unpack_params, [Word(24)]);
        [
            bin_code,
            bin_uniforms,
            render_code,
            render_uniforms,
            format,
            instances,
            bin,
            render,
        ]
    }
}

/// # Safety
/// Supply a complete 24-byte sampler state.
pub(super) unsafe fn sampler(data: *const u8) -> [u32; 4] {
    // SAFETY: The two LOD floats, anisotropy flag and maximum are initialized.
    unsafe {
        decode(
            data,
            pectin_unpack_sampler,
            [Word(48), Word(44), Flag(60), Word(16)],
        )
    }
}

/// # Safety
/// Supply a complete 24-byte texture state.
pub(super) unsafe fn texture(data: *const u8) -> [u32; 4] {
    // SAFETY: Select type, image width and height, then the base pointer.
    unsafe {
        decode(
            data,
            pectin_unpack_texture,
            [Word(56), Word(68), Word(64), Word(80)],
        )
    }
}
