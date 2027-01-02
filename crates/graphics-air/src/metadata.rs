//! Metal data types shared by the two AIR reflection interfaces.
//! Values follow graphics/compiler/air_metadata.h at 938813d3.

pub(super) const STRUCT: u32 = 1;
pub(super) const ARRAY: u32 = 2;
pub(super) const FLOAT: u32 = 3;
pub(super) const FLOAT2X2: u32 = 7;
pub(super) const HALF: u32 = 16;
pub(super) const HALF2X2: u32 = 20;
pub(super) const TEXTURE: u32 = 58;
pub(super) const SAMPLER: u32 = 59;
pub(super) const POINTER: u32 = 60;
pub(super) const VOID: u32 = 61;

// AIR spelling, MTLDataType and packed element size in bytes. The next
// three data types after each scalar are its two-, three- and four-vectors.
pub(super) const SCALARS: &[(&[u8], u32, u32)] = &[
    (b"float", FLOAT, 4),
    (b"half", HALF, 2),
    (b"int", 29, 4),
    (b"uint", 33, 4),
    (b"short", 37, 2),
    (b"ushort", 41, 2),
    (b"char", 45, 1),
    (b"uchar", 49, 1),
    (b"bool", 53, 1),
    (b"long", 81, 8),
    (b"ulong", 85, 8),
    (b"bfloat", 121, 2),
];
