//! Catalog and translations from graphics/compiler/mfcs.c at 2bcf1b8.
//! Keep the original fmt_id order, format prefix and native V3D numbers
//! independent of the production catalog and Metal target map.

#[repr(u8)]
#[derive(Clone, Copy, PartialEq)]
enum Id {
    Rgba8 = 1,
    Bgra8 = 2,
    R8 = 3,
    A8 = 4,
    Rg8 = 5,
    Rgba16F = 6,
    Rg16F = 7,
    R16F = 8,
    Rgba32F = 9,
    Rg32F = 10,
    R32F = 11,
    Rgba16Un = 12,
    Rg16Un = 13,
    R16Un = 14,
    Rgb10A2 = 15,
    Gbgr422 = 16,
    Bgrg422 = 17,
    X420 = 18,
    R32Ui = 19,
    D32F = 20,
    D16 = 21,
    Rg16Ui = 22,
    Rgb10A2Ui = 23,
    S8 = 24,
    Int = 25,
    Astc = 26,
    Etc = 27,
    Rg11B10F = 28,
    Rgb9E5 = 29,
    Snorm = 30,
    Packed16 = 31,
    Bc = 32,
}
use Id::*;

pub(crate) struct Entry {
    pub(crate) metal: u32,
    id: Id,
    // Bytes, sRGB, has alpha, channels, component bits and signed flag.
    flags: [u8; 6],
}

const fn entry(metal: u32, id: Id, flags: [u8; 6]) -> Entry {
    Entry { metal, id, flags }
}

pub(crate) static CATALOG: &[Entry] = &[
    entry(1, A8, [1, 0, 1, 0, 0, 0]),
    entry(10, R8, [1, 0, 0, 0, 0, 0]),
    entry(11, R8, [1, 1, 0, 0, 0, 0]),
    entry(20, R16Un, [2, 0, 0, 0, 0, 0]),
    entry(25, R16F, [2, 0, 0, 0, 0, 0]),
    entry(30, Rg8, [2, 0, 0, 0, 0, 0]),
    entry(31, Rg8, [2, 1, 0, 0, 0, 0]),
    entry(55, R32F, [4, 0, 0, 0, 0, 0]),
    entry(60, Rg16Un, [4, 0, 0, 0, 0, 0]),
    entry(63, Rg16Ui, [4, 0, 0, 0, 0, 0]),
    entry(194, Astc, [16, 1, 1, 0, 0, 0]),
    entry(212, Astc, [16, 0, 1, 0, 0, 0]),
    entry(65, Rg16F, [4, 0, 0, 0, 0, 0]),
    entry(70, Rgba8, [4, 0, 1, 0, 0, 0]),
    entry(71, Rgba8, [4, 1, 1, 0, 0, 0]),
    entry(80, Bgra8, [4, 0, 1, 0, 0, 0]),
    entry(81, Bgra8, [4, 1, 1, 0, 0, 0]),
    entry(90, Rgb10A2, [4, 0, 1, 0, 0, 0]),
    entry(105, Rg32F, [8, 0, 0, 0, 0, 0]),
    entry(110, Rgba16Un, [8, 0, 1, 0, 0, 0]),
    entry(115, Rgba16F, [8, 0, 1, 0, 0, 0]),
    entry(125, Rgba32F, [16, 0, 1, 0, 0, 0]),
    entry(240, Gbgr422, [2, 0, 0, 0, 0, 0]),
    entry(241, Bgrg422, [2, 0, 0, 0, 0, 0]),
    entry(53, R32Ui, [4, 0, 0, 0, 0, 0]),
    entry(252, D32F, [4, 0, 0, 0, 0, 0]),
    entry(250, D16, [2, 0, 0, 0, 0, 0]),
    entry(13, Int, [1, 0, 0, 1, 8, 0]),
    entry(14, Int, [1, 0, 0, 1, 8, 1]),
    entry(23, Int, [2, 0, 0, 1, 16, 0]),
    entry(24, Int, [2, 0, 0, 1, 16, 1]),
    entry(33, Int, [2, 0, 0, 2, 8, 0]),
    entry(34, Int, [2, 0, 0, 2, 8, 1]),
    entry(54, Int, [4, 0, 0, 1, 32, 1]),
    entry(64, Int, [4, 0, 0, 2, 16, 1]),
    entry(73, Int, [4, 0, 1, 4, 8, 0]),
    entry(74, Int, [4, 0, 1, 4, 8, 1]),
    entry(103, Int, [8, 0, 0, 2, 32, 0]),
    entry(104, Int, [8, 0, 0, 2, 32, 1]),
    entry(113, Int, [8, 0, 1, 4, 16, 0]),
    entry(114, Int, [8, 0, 1, 4, 16, 1]),
    entry(123, Int, [16, 0, 1, 4, 32, 0]),
    entry(124, Int, [16, 0, 1, 4, 32, 1]),
    entry(94, Rgb10A2, [4, 0, 1, 0, 0, 0]),
    entry(92, Rg11B10F, [4, 0, 0, 0, 0, 0]),
    entry(186, Astc, [16, 1, 1, 0, 0, 0]),
    entry(187, Astc, [16, 1, 1, 0, 0, 0]),
    entry(188, Astc, [16, 1, 1, 0, 0, 0]),
    entry(189, Astc, [16, 1, 1, 0, 0, 0]),
    entry(190, Astc, [16, 1, 1, 0, 0, 0]),
    entry(192, Astc, [16, 1, 1, 0, 0, 0]),
    entry(193, Astc, [16, 1, 1, 0, 0, 0]),
    entry(195, Astc, [16, 1, 1, 0, 0, 0]),
    entry(196, Astc, [16, 1, 1, 0, 0, 0]),
    entry(197, Astc, [16, 1, 1, 0, 0, 0]),
    entry(198, Astc, [16, 1, 1, 0, 0, 0]),
    entry(199, Astc, [16, 1, 1, 0, 0, 0]),
    entry(200, Astc, [16, 1, 1, 0, 0, 0]),
    entry(204, Astc, [16, 0, 1, 0, 0, 0]),
    entry(205, Astc, [16, 0, 1, 0, 0, 0]),
    entry(206, Astc, [16, 0, 1, 0, 0, 0]),
    entry(207, Astc, [16, 0, 1, 0, 0, 0]),
    entry(208, Astc, [16, 0, 1, 0, 0, 0]),
    entry(210, Astc, [16, 0, 1, 0, 0, 0]),
    entry(211, Astc, [16, 0, 1, 0, 0, 0]),
    entry(213, Astc, [16, 0, 1, 0, 0, 0]),
    entry(214, Astc, [16, 0, 1, 0, 0, 0]),
    entry(215, Astc, [16, 0, 1, 0, 0, 0]),
    entry(216, Astc, [16, 0, 1, 0, 0, 0]),
    entry(217, Astc, [16, 0, 1, 0, 0, 0]),
    entry(218, Astc, [16, 0, 1, 0, 0, 0]),
    entry(12, Snorm, [1, 0, 0, 1, 8, 0]),
    entry(32, Snorm, [2, 0, 0, 2, 8, 0]),
    entry(72, Snorm, [4, 0, 1, 4, 8, 0]),
    entry(22, Snorm, [2, 0, 0, 1, 16, 0]),
    entry(62, Snorm, [4, 0, 0, 2, 16, 0]),
    entry(112, Snorm, [8, 0, 1, 4, 16, 0]),
    entry(93, Rgb9E5, [4, 0, 0, 0, 0, 0]),
    entry(40, Packed16, [2, 0, 0, 0, 0, 0]),
    entry(41, Packed16, [2, 0, 1, 0, 0, 0]),
    entry(42, Packed16, [2, 0, 1, 0, 0, 0]),
    entry(43, Packed16, [2, 0, 1, 0, 0, 0]),
    entry(130, Bc, [8, 0, 1, 1, 0, 0]),
    entry(131, Bc, [8, 1, 1, 1, 0, 0]),
    entry(132, Bc, [16, 0, 1, 2, 0, 0]),
    entry(133, Bc, [16, 1, 1, 2, 0, 0]),
    entry(134, Bc, [16, 0, 1, 3, 0, 0]),
    entry(135, Bc, [16, 1, 1, 3, 0, 0]),
    entry(140, Bc, [8, 0, 0, 4, 0, 0]),
    entry(141, Bc, [8, 0, 0, 4, 0, 1]),
    entry(142, Bc, [16, 0, 0, 5, 0, 0]),
    entry(143, Bc, [16, 0, 0, 5, 0, 1]),
    entry(91, Rgb10A2Ui, [4, 0, 1, 0, 0, 0]),
    entry(253, S8, [1, 0, 0, 0, 0, 0]),
    entry(170, Etc, [8, 0, 0, 6, 0, 0]),
    entry(172, Etc, [8, 0, 0, 7, 0, 0]),
    entry(174, Etc, [16, 0, 0, 8, 0, 0]),
    entry(176, Etc, [16, 0, 0, 9, 0, 0]),
    entry(178, Etc, [16, 0, 1, 4, 0, 0]),
    entry(179, Etc, [16, 1, 1, 5, 0, 0]),
    entry(180, Etc, [8, 0, 0, 0, 0, 0]),
    entry(181, Etc, [8, 1, 0, 1, 0, 0]),
    entry(182, Etc, [8, 0, 1, 2, 0, 0]),
    entry(183, Etc, [8, 1, 1, 3, 0, 0]),
    entry(543, X420, [2, 0, 0, 0, 0, 0]),
];

// mf_format tags checked against mfv3d.h by the native texture adapter.
fn target(metal: u32) -> Option<u8> {
    Some(match metal {
        70 => 1,   // RGBA8_UNORM
        71 => 16,  // RGBA8_SRGB
        80 => 0,   // BGRA8_UNORM
        81 => 17,  // BGRA8_SRGB
        115 => 3,  // RGBA16F
        554 => 19, // BGR10_XR
        63 => 18,  // RG16_UINT
        65 => 8,   // RG16F
        25 => 9,   // R16F
        125 => 10, // RGBA32F
        105 => 11, // RG32F
        55 => 12,  // R32F
        10 => 13,  // R8_UNORM
        30 => 14,  // RG8_UNORM
        90 => 15,  // RGB10A2_UNORM
        94 => 20,  // BGR10A2_UNORM
        92 => 22,  // RG11B10F
        93 => 58,  // RGB9E5
        40 => 23,  // RGB565
        41 => 25,  // RGB5A1
        42 => 24,  // RGBA4
        43 => 26,  // BGR5A1
        53 => 2,   // R32_UINT
        13 => 4,   // R8_UINT
        14 => 27,  // R8_SINT
        23 => 32,  // R16_UINT
        24 => 33,  // R16_SINT
        33 => 28,  // RG8_UINT
        34 => 29,  // RG8_SINT
        54 => 37,  // R32_SINT
        64 => 34,  // RG16_SINT
        73 => 30,  // RGBA8_UINT
        74 => 31,  // RGBA8_SINT
        91 => 42,  // RGB10A2_UINT
        103 => 38, // RG32_UINT
        104 => 39, // RG32_SINT
        113 => 35, // RGBA16_UINT
        114 => 36, // RGBA16_SINT
        123 => 40, // RGBA32_UINT
        124 => 41, // RGBA32_SINT
        20 => 43,  // R16_UNORM
        60 => 44,  // RG16_UNORM
        110 => 45, // RGBA16_UNORM
        12 => 49,  // R8_SNORM
        32 => 50,  // RG8_SNORM
        72 => 51,  // RGBA8_SNORM
        22 => 46,  // R16_SNORM
        62 => 47,  // RG16_SNORM
        112 => 48, // RGBA16_SNORM
        _ => return None,
    })
}

impl Entry {
    pub(crate) fn subsampled(&self) -> bool {
        matches!(self.id, Gbgr422 | Bgrg422 | X420)
    }

    pub(crate) fn tmu_only(&self) -> bool {
        matches!(self.id, Astc | Etc)
    }

    pub(crate) fn alignment(&self) -> u32 {
        let bytes = u32::from(self.flags[0]);
        if bytes > 4 {
            8
        } else if self.subsampled() {
            4
        } else {
            bytes
        }
    }

    pub(crate) fn sampled(&self) -> Option<(u8, [u8; 4], bool)> {
        let [_, srgb, _, channels, bits, _] = self.flags;
        let rgba = [2, 3, 4, 5];
        let rgb = [2, 3, 4, 1];
        let rg = [2, 3, 0, 1];
        let r = [2, 0, 0, 1];
        Some(match self.id {
            Astc => {
                // Both ASTC ranges skip a Metal number after 6x6.
                let (base, first) = if srgb != 0 { (83, 186) } else { (69, 204) };
                let index = (self.metal - first) as u8;
                (base + index - u8::from(index > 5), rgba, false)
            }
            Etc => {
                let swizzle = match channels {
                    0..2 => rgb,
                    2..6 => rgba,
                    6..8 => r,
                    _ => rg,
                };
                (59 + channels, swizzle, false)
            }
            Rgba8 => (if srgb != 0 { 16 } else { 1 }, rgba, false),
            Bgra8 => (if srgb != 0 { 17 } else { 0 }, rgba, false),
            R8 if srgb == 0 => (13, r, false),
            A8 => (13, [0, 0, 0, 2], false),
            Rg8 if srgb == 0 => (14, rg, false),
            Rgba16F => (3, rgba, false),
            Rg16F => (8, rg, false),
            R16F => (9, r, false),
            Rgb10A2 => (if self.metal == 94 { 20 } else { 15 }, rgba, false),
            Rg11B10F => (22, rgb, false),
            Rgb9E5 => (58, rgb, false),
            Packed16 => match self.metal {
                40 => (23, rgb, false),
                41 => (25, rgba, false),
                42 => (24, rgba, false),
                _ => (26, rgba, false),
            },
            Bc if channels <= 3 => (52 + (channels - 1) * 2 + srgb, rgba, false),
            Snorm if bits == 8 => match channels {
                1 => (49, r, false),
                2 => (50, rg, false),
                _ => (51, rgba, false),
            },
            Rgba32F => (10, rgba, true),
            Rg32F => (11, rg, true),
            R32F => (12, r, true),
            _ => return None,
        })
    }

    pub(crate) fn compare(&self, index: usize, actual: &super::Format) {
        assert_eq!(actual.metal, self.metal);
        assert_eq!(actual.kind as u8, self.id as u8);
        assert_eq!(
            [
                actual.bytes,
                actual.srgb,
                actual.alpha,
                actual.channels,
                actual.bits,
                actual.signed
            ],
            self.flags
        );
        assert_eq!(usize::from(actual.key), index + 1);
        assert!(core::ptr::eq(actual, super::from_key(actual.key).unwrap()));
        let integer = matches!(self.id, Int | Rg16Ui | R32Ui | Rgb10A2Ui | S8);
        let inexact = matches!(self.id, Rgb10A2 | Rgba16F | Rg16F | R16F | Rg11B10F);
        assert_eq!(actual.integer, u8::from(integer));
        assert_eq!(actual.subsampled, u8::from(self.subsampled()));
        assert_eq!(actual.tmu_only, u8::from(self.tmu_only()));
        assert_eq!(actual.inexact, u8::from(inexact));
        assert_eq!(u32::from(actual.alignment), self.alignment());
        if self.id == Packed16 {
            let fields = [
                [[11, 5], [5, 6], [0, 5], [0, 0]],
                [[11, 5], [6, 5], [1, 5], [0, 1]],
                [[12, 4], [8, 4], [4, 4], [0, 4]],
                [[10, 5], [5, 5], [0, 5], [15, 1]],
            ];
            assert_eq!(actual.packed, fields[(self.metal - 40) as usize]);
        }
        if let Some((format, swizzle, wide)) = self.sampled() {
            assert_eq!(actual.tmu, format);
            assert_eq!(actual.swizzle, swizzle);
            assert_eq!(actual.wide, u8::from(wide));
        } else {
            assert_eq!((actual.tmu, actual.wide), (u8::MAX, 0));
        }
    }
}

pub(crate) fn compare(metal: u32) -> Option<&'static Entry> {
    assert_eq!(super::target(metal), target(metal));
    let expected = CATALOG
        .iter()
        .enumerate()
        .find(|(_, entry)| entry.metal == metal);
    let actual = super::lookup(metal);
    assert_eq!(actual.is_some(), expected.is_some());
    let (index, entry) = expected?;
    entry.compare(index, actual.unwrap());
    Some(entry)
}
