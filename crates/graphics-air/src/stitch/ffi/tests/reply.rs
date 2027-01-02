//! Inspect every byte of the expected replies. Offsets and lengths below
//! follow the MTLPSBIN layout documented in air_stitch.c at d70ea55f.

pub(super) enum Reply {
    Void,
    Textures { kind: u32, access: u32 },
    Structs { half: bool, fields: usize },
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn bytes(&mut self, expected: &[u8]) {
        let (actual, rest) = self.0.split_at(expected.len());
        assert_eq!(actual, expected);
        self.0 = rest;
    }

    fn words(&mut self, expected: &[u32]) {
        for word in expected {
            self.bytes(&word.to_le_bytes());
        }
    }

    fn entry(&mut self, name: &core::ffi::CStr, ty: [u32; 8]) {
        self.bytes(name.to_bytes_with_nul());
        self.words(&[0x14, 0, 0]);
        self.words(&ty);
    }
}

impl Reply {
    pub(super) fn check(&self, data: &[u8]) {
        // Complete section length, padded end, end of arguments and entry count.
        let (length, end, args_end, entries): (u32, u32, u32, u32) = match self {
            Self::Void => (110, 192, 74, 1),
            Self::Textures { .. } | Self::Structs { fields: 1, .. } => (479, 560, 443, 6),
            Self::Structs { fields: 64, .. } => (3314, 3400, 3278, 6),
            _ => panic!("unexpected fixture layout"),
        };
        assert_eq!(data.len(), end as usize);
        let mut r = Reader(data);
        r.words(&[0xef13c710, 8, 0x134b112, 0, 0x50, 0, length, 0]);
        for _ in 0..3 {
            r.words(&[end, 0, 0, 0]);
        }
        r.bytes(b"MTLPSBIN");
        r.words(&[0x20001]);
        r.bytes(&[0]);
        r.words(&[0, args_end, entries]);
        match *self {
            Self::Void => r.entry(c"", [61, 0, 0, 0, 0, 0, 0, 0]),
            Self::Textures { kind, access } => {
                Self::world(&mut r, 12, 1);
                r.entry(c"image", [58, 0, 0, 3, kind, 0, access, 0]);
                r.entry(c"images", [2, 24, 8, 58, kind, 0, access, 3]);
                Self::remaining(&mut r, 5);
            }
            Self::Structs { half, fields } => {
                Self::world(&mut r, if half { 25 } else { 12 }, fields);
                r.entry(
                    c"image",
                    [58, 0, 0, if half { 16 } else { 3 }, 0x10008, 0, 0, 0],
                );
                r.entry(c"images", [2, 24, 8, 1, 0, 0, 0, 3]);
                let result = if half {
                    18
                } else if fields == 64 {
                    6
                } else {
                    5
                };
                Self::remaining(&mut r, result);
            }
        }
        for _ in 0..entries {
            r.words(&[0]);
        }
        r.words(&[u32::MAX, 0, 0, 0, 0, 0, 0, length, 0]);
        r.bytes(&[0; 8][..(end - 0x50 - length) as usize]);
        assert!(r.0.is_empty());
    }

    fn world(r: &mut Reader<'_>, matrix: u32, fields: usize) {
        r.entry(c"world", [60, 64, 16, 1, 0, 0, 2, 0]);
        r.bytes(b"World\0");
        r.words(&[1]);
        r.bytes(b"frame\0");
        r.words(&[16, u32::MAX, 1, 48, 16, 0, 0, 0, 0, 0]);
        r.bytes(&[0]); // Nested structs omit the type name.
        r.words(&[fields as u32]);
        for _ in 0..fields {
            r.bytes(b"axes\0");
            r.words(&[0, u32::MAX, matrix, 48, 16, 0, 0, 0, 0, 0]);
        }
    }

    fn remaining(r: &mut Reader<'_>, result: u32) {
        r.entry(c"s", [59, 0, 0, 0, 0, 0, 0, 0]);
        r.entry(c"a", [0; 8]);
        r.entry(c"", [result, 16, 16, 0, 0, 0, 0, 0]);
    }
}
