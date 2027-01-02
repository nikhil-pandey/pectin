// SPDX-License-Identifier: MIT
//! The software-frame and canvas cases in tests/drivers/scanout_host_test.cpp at bffb5666.
use super::super::frame::{Access, Canvas, SoftwareFrame};
use super::super::{Raster, Rect};

// Store both pairs and single words as bytes, then inspect each pixel
// independently of the access width selected by the renderer.
#[repr(align(8))]
struct Framebuffer<const N: usize>([u8; N]);

impl<const N: usize> Framebuffer<N> {
    fn new(words: &[u32]) -> Self {
        let mut data = [0; N];
        for (chunk, pixel) in data.as_chunks_mut::<4>().0.iter_mut().zip(words) {
            *chunk = pixel.to_le_bytes();
        }
        Self(data)
    }

    fn pixel(&self, index: usize) -> u32 {
        u32::from_le_bytes(self.0[4 * index..4 * index + 4].try_into().unwrap())
    }

    fn access<const M: usize>(&mut self, src: &Framebuffer<M>, op: Access) -> u32 {
        use Access::*;
        match op {
            Source(at) => return src.pixel(at as usize / 4),
            Destination(at) => return self.pixel(at as usize / 4),
            Write(at, value) => self.0[at as usize..][..4].copy_from_slice(&value.to_le_bytes()),
            Copy32 {
                from,
                to,
                count,
                alpha,
            } => {
                for i in 0..count as usize {
                    let pixel = src.pixel(from as usize / 4 + i) | alpha;
                    self.0[to as usize + 4 * i..][..4].copy_from_slice(&pixel.to_le_bytes());
                }
            }
            Copy64 {
                from,
                to,
                count,
                alpha,
            } => {
                for i in 0..count as usize {
                    let bytes = &src.0[from as usize + 8 * i..][..8];
                    let pair = u64::from_le_bytes(bytes.try_into().unwrap()) | alpha;
                    self.0[to as usize + 8 * i..][..8].copy_from_slice(&pair.to_le_bytes());
                }
            }
            Clear32 { to, count, pixel } => {
                for i in 0..count as usize {
                    self.0[to as usize + 4 * i..][..4].copy_from_slice(&pixel.to_le_bytes());
                }
            }
            Clear64 { to, count, pixel } => {
                for i in 0..count as usize {
                    self.0[to as usize + 8 * i..][..8].copy_from_slice(&pixel.to_le_bytes());
                }
            }
        }
        0
    }
}

fn raster(width: u32, height: u32, pitch: u32) -> Raster {
    Raster {
        width,
        height,
        pitch,
    }
}

#[test]
fn software_frame() {
    let mut request = [0; 0x108 / 4];
    request[0xd8 / 4] = 0x8000_0007;
    request[0xdc / 4] = 2;
    request[0xe0 / 4] = 0xff12_3456;
    request[0x54 / 4] = 19;
    request[0x58 / 4] = 20;
    request[0x5c / 4] = 21;
    request[0xa8 / 4] = 1;
    request[0xb0 / 4] = 2;
    request[0xb4 / 4] = 1;
    request[0x80 / 4] = 1;
    request[0x88 / 4] = 1;
    request[0x8c / 4] = 1;
    let decode = |request: &[u32; 0x108 / 4], bytes, background| {
        let mut frame = SoftwareFrame {
            background,
            ..SoftwareFrame::default()
        };
        frame.decode(bytes, || Some(request));
        frame
    };
    assert_eq!(decode(&request, 0x107, 0).count, 0);
    assert_eq!(decode(&request, 0x6e0, 0).count, 0);
    let mut frame = decode(&request, 0x108, 0);
    assert_eq!((frame.count, frame.planes[0].surface), (2, 19));
    assert_eq!((frame.planes[1].surface, frame.planes[1].slot), (21, 2));

    let mut out = Framebuffer::<40>::new(&[]);
    let src = Framebuffer::<8>::new(&[0x1133_4455, 0x8011_2233]);
    let mut canvas = Canvas {
        input: src.0.as_ptr().addr(),
        output: out.0.as_ptr().addr(),
        source: raster(2, 1, 8),
        target: raster(4, 2, 20),
        bytes: 8,
    };
    let mut base = frame.planes[0];
    base.destination.x = -1;
    assert!(!frame.paint(&canvas, &base, &mut |op| out.access(&src, op)));
    base.destination.x = 3;
    assert!(!frame.paint(&canvas, &base, &mut |op| out.access(&src, op)));
    canvas.bytes = 7;
    let first = frame.planes[0];
    assert!(!frame.paint(&canvas, &first, &mut |op| out.access(&src, op)));
    assert!(!frame.painted);
    assert_eq!(out.0, [0; 40]);
    canvas.bytes = 8;
    assert!(frame.paint(&canvas, &first, &mut |op| out.access(&src, op)) && frame.painted);
    assert_eq!(
        (out.pixel(0), out.pixel(1), out.pixel(2)),
        (0xff56_3412, 0xff33_4455, 0xff11_2233)
    );
    assert_eq!((out.pixel(5), out.pixel(8)), (out.pixel(0), out.pixel(0)));
    assert_eq!((out.pixel(4), out.pixel(9)), (0, 0));
    let second = frame.planes[1];
    assert!(frame.paint(&canvas, &second, &mut |op| out.access(&src, op)));
    // Premultiplied 0x80112233 over 0xff334455 retains 127/255 of the background.
    assert_eq!(
        (out.pixel(1), out.pixel(4), out.pixel(9)),
        (0xff2a_445d, 0, 0)
    );
    request[0xd8 / 4] = 1;
    request[0xdc / 4] = 1;
    assert_eq!(decode(&request, 0x108, 1).count, 0);
    request[0x104 / 4] = 8;
    let mode8 = decode(&request, 0x108, 5);
    assert_eq!((mode8.count, mode8.background), (1, 5));
    request[0x54 / 4] = 0;
    assert_eq!(decode(&request, 0x108, 5).count, 0);
}

#[test]
fn canvas() {
    let mut out = Framebuffer::<64>::new(&[]);
    let pixels = [1, 2, 3, 4, 5, 6];
    let source = Framebuffer::<24>::new(&pixels);
    let mut canvas = Canvas {
        input: source.0.as_ptr().addr(),
        output: out.0.as_ptr().addr(),
        source: raster(5, 1, 24),
        target: raster(5, 2, 32),
        bytes: 24,
    };
    canvas.clear(0xcc11_2233, &mut |op| out.access(&source, op));
    for i in 0..16 {
        assert_eq!(out.pixel(i), if i % 8 < 4 { 0xcc33_2211 } else { 0 });
    }
    let row = |x, y, width| Rect {
        x,
        y,
        width,
        height: 1,
    };
    let draw = |canvas: &Canvas, out: &mut Framebuffer<64>, from, to| {
        canvas.draw(from, to, true, None, &mut |op| out.access(&source, op));
    };
    draw(&canvas, &mut out, row(0, 0, 5), row(0, 0, 5));
    for (i, &pixel) in pixels[..5].iter().enumerate() {
        assert_eq!(out.pixel(i), pixel | 0xff00_0000);
    }
    draw(&canvas, &mut out, row(1, 0, 2), row(1, 1, 4));
    assert_eq!((out.pixel(9), out.pixel(10)), (0xff00_0002, 0xff00_0002));
    assert_eq!((out.pixel(11), out.pixel(12)), (0xff00_0003, 0xff00_0003));
    assert_eq!(out.pixel(13), 0);
    draw(&canvas, &mut out, row(0, 0, 3), row(1, 1, 3));
    assert_eq!((out.pixel(9), out.pixel(10)), (0xff00_0001, 0xff00_0002));
    draw(&canvas, &mut out, row(0, 0, 1), row(i32::MAX, 0, 1));
    draw(&canvas, &mut out, row(1, 0, 4), row(2, 0, 4));
    canvas.bytes -= 1;
    draw(&canvas, &mut out, row(1, 0, 1), row(0, 0, 1));
    for (i, &pixel) in pixels[..5].iter().enumerate() {
        assert_eq!(out.pixel(i), pixel | 0xff00_0000);
    }
}

// Pitched firmware boot buffers from hotplug_host_test.cpp at e004004e.
// The mapping is ordinary word storage here. Apply the selected 32- or
// 64-bit alpha mask to the corresponding number of pixels.
#[test]
fn boot_frame() {
    use std::vec;

    const PITCH: usize = 1936;
    let mut pixels = vec![0xff00_0000u32; PITCH * 1080];
    for row in pixels.as_chunks_mut::<PITCH>().0 {
        row[1920] = 0xffff_ffff;
    }
    pixels[539 * PITCH + 959] = 0xff12_3456;
    pixels[540 * PITCH + 960] = 0xffab_cdef;
    let copy = |target: Raster, out: &mut [u32], bytes| {
        let canvas = Canvas {
            input: pixels.as_ptr().addr(),
            output: out.as_ptr().addr(),
            source: raster(1920, 1080, PITCH as u32 * 4),
            target,
            bytes,
        };
        canvas.copy_boot_frame(&mut |op| {
            let (from, to, count, mask) = match op {
                Access::Copy32 {
                    from,
                    to,
                    count,
                    alpha,
                } => (from, to, count, [alpha; 2]),
                Access::Copy64 {
                    from,
                    to,
                    count,
                    alpha,
                } => (from, to, count * 2, [alpha as u32, (alpha >> 32) as u32]),
                _ => panic!("expected an opaque boot copy"),
            };
            let src = from as usize / 4;
            let dst = to as usize / 4;
            for i in 0..count as usize {
                out[dst + i] = pixels[src + i] | mask[i & 1];
            }
            0
        })
    };
    let bytes = pixels.len() as u64 * 4;
    for (width, height) in [
        (1920, 1080),
        (1280, 720),
        (2560, 1080),
        (3840, 2160),
        (1365, 1200),
    ] {
        let pitch = (width + 15) & !15;
        let mut out = vec![0; (pitch * height) as usize];
        assert!(copy(raster(width, height, pitch * 4), &mut out, bytes));
        let center = ((height / 2) * pitch + width / 2) as usize;
        for (i, &pixel) in out.iter().enumerate() {
            if i == center {
                assert_eq!(pixel, 0xffab_cdef);
            } else if i == center - pitch as usize - 1 {
                assert_eq!(pixel, 0xff12_3456);
            } else {
                assert_eq!(pixel & 0xff_ffff, 0);
            }
        }
    }
    let mut sentinel = [0x1234_5678];
    assert!(!copy(raster(1, 1, 4), &mut sentinel, bytes - 1));
    assert_eq!(sentinel, [0x1234_5678]);
}
