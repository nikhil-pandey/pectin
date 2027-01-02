//! Byte copies and comparisons from tests/graphics/upload_parity.c at 3af8a84c.
use super::{Upload, same_rows};
use crate::compositor::tests::{bpp, expected_layout, images, second};

struct Plane {
    offset: u32,
    stride: u32,
    pitch: u32,
    bytes: u32,
    height: u32,
}

impl Plane {
    fn write(&self, expected: &mut [u8], source: &[u8]) {
        let dst = &mut expected[self.offset as usize..];
        for y in 0..self.height {
            for x in 0..self.stride {
                if x < self.bytes || self.stride == self.pitch {
                    dst[(y * self.stride + x) as usize] = source[(y * self.pitch + x) as usize];
                }
            }
        }
    }

    fn check(&self, result: &[u8], source: &mut [u8]) {
        let packed = &result[self.offset as usize..];
        assert!(self.stride >= self.bytes && self.pitch >= self.bytes);
        assert!(packed.len() >= (self.height * self.stride) as usize);
        let same = |input: &[u8]| {
            assert!(input.len() >= (self.height * self.pitch) as usize);
            // SAFETY: The checks above cover each active row in both arrays.
            unsafe {
                same_rows(
                    packed.as_ptr(),
                    self.stride,
                    input.as_ptr(),
                    self.pitch,
                    self.bytes,
                    self.height,
                )
            }
        };
        assert!(same(source));
        if self.pitch > self.bytes {
            source[self.bytes as usize] ^= 1;
            assert!(same(source));
        }
        let last = (self.height - 1) * self.pitch + self.bytes - 1;
        source[last as usize] ^= 1;
        assert_ne!(
            packed[((self.height - 1) * self.stride + self.bytes - 1) as usize],
            source[last as usize]
        );
        assert!(!same(source));
    }
}

#[test]
fn copies_preserve_padding_and_compare_only_active_bytes() {
    for image in images().filter(|i| (1..=31).contains(&i.width) && (1..=7).contains(&i.height)) {
        let layout = expected_layout(image).unwrap();
        assert!((1..=4096).contains(&layout.size));
        for flags in 0..8 {
            let mut src: [u8; 4096] = core::array::from_fn(|i| (i * 37) as u8);
            let mut alpha: [u8; 4096] = core::array::from_fn(|i| (i * 13) as u8);
            let mut expected = [0xab; 4096];
            let mut actual = [0xab; 4096];
            let first = Plane {
                offset: 0,
                stride: layout.pitch,
                pitch: layout.pitch + if flags & 1 != 0 { 8 } else { 0 },
                bytes: image.width * bpp(image.fmt),
                height: image.height,
            };
            let (bytes, height) = second(image);
            let other = Plane {
                offset: layout.offset,
                stride: layout.second_pitch,
                pitch: layout.second_pitch + if flags & 2 != 0 { 4 } else { 0 },
                bytes,
                height,
            };
            let with_second = matches!(image.fmt, 8 | 14 | 15) && flags & 4 == 0;
            first.write(&mut expected, &src);
            if with_second {
                other.write(&mut expected, &alpha);
            }
            let upload = Upload {
                image,
                pitch: first.pitch,
                second_pitch: if with_second { other.pitch } else { 0 },
                pixels: src.as_ptr(),
                second: if with_second {
                    alpha.as_ptr()
                } else {
                    core::ptr::null()
                },
            };
            // SAFETY: The reference writes checked both pitches and destinations.
            // Images are at most 31 by 7 with 16 bytes per pixel, plus up to 8
            // padding bytes per row. The three arrays have disjoint storage.
            unsafe {
                upload.copy_to(
                    actual.as_mut_ptr(),
                    layout.pitch,
                    layout.offset,
                    layout.second_pitch,
                );
            }
            assert_eq!(actual, expected);
            first.check(&actual, &mut src);
            if with_second {
                other.check(&actual, &mut alpha);
            }
        }
    }
}
