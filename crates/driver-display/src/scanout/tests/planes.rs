// SPDX-License-Identifier: MIT
//! Desktop and cursor display-list cases from scanout_host_test.cpp at 11621787.
//! The expected HVS words are independent of the Rust instruction builder.

use super::super::{Output, Plane, Raster, Rect, available, coefficient_word, pointer_word};

const HD: Raster = raster(1920, 1080, 7680);
const QHD: Raster = raster(2560, 1440, 10240);
const CONTEXT: u32 = 0xc0c0_c0c0;
const END: u32 = 0x8000_0000;

const fn raster(width: u32, height: u32, pitch: u32) -> Raster {
    Raster {
        width,
        height,
        pitch,
    }
}

fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn empty() -> Plane {
    Plane {
        words: [0; 19],
        size: 0,
    }
}

fn desktop(base: &[u32; 8], source: Raster, target: Raster, port: u32, area: Rect) -> Plane {
    let mut plane = empty();
    let output = Output {
        width: target.width,
        height: target.height,
        port,
        filter: 0x6c0,
    };
    plane.desktop(base, source, output, area);
    plane
}

#[test]
fn display_scaling() {
    let frame = Raster::for_copy(1280, 720, QHD, 1280 * 720 * 4);
    for i in 0..5 {
        assert_eq!(coefficient_word(i), coefficient_word(10 - i));
    }
    for d0 in [false, true] {
        let base = [
            if d0 { 0x490c_c007 } else { 0x6000_c007 },
            0,
            if d0 { 0xfff0 } else { 0x4000_fff0 },
            (1439 << 16) | 2559,
            0,
            0x0100_0801,
            0xabc0_0000,
            10240,
        ];
        let show = |source, target, port| desktop(&base, source, target, port, Rect::default());
        let native = show(Raster::EMPTY, QHD, 1);
        assert_eq!(native.size, 9);
        assert_eq!(native.words[0], if d0 { 0x490c_c007 } else { 0x4900_c007 });
        assert_eq!(pointer_word(native.words[0]), 5);
        assert_eq!(native.words[7], base[7]);

        // The swap chooses between two destinations for the same 720p frame.
        let a = show(frame, HD, 0);
        let b = show(frame, QHD, 1);
        assert_eq!((a.size, b.size), (18, 18));
        assert_eq!(a.words[3], (1079 << 16) | 1919);
        assert_eq!(b.words[3], base[3]);
        assert_eq!((a.words[9], b.words[9]), (0, 512));
        assert_eq!(b.words[0], if d0 { 0x520c_4007 } else { 0x5200_4007 });
        assert_eq!(b.words[2], base[2]);
        assert_eq!(b.words[4], (719 << 16) | 1279);
        assert_eq!(pointer_word(b.words[0]), 6);
        assert_eq!(&b.words[6..9], &[base[5], base[6], 5120]);
        assert_eq!(&b.words[10..13], &[0x4080_0060, 0x4080_0060, CONTEXT]);
        assert_eq!((b.words[13], b.words[16]), (0x6c0, 0x6c0));
        assert_eq!(b.words[17], END);
        assert_eq!((b.words[0] >> 24) & 63, b.size);
        let cursor_update = show(frame, QHD, 1);
        assert_eq!(&cursor_update.words[..18], &b.words[..18]);
        let restored = show(QHD, QHD, 1);
        assert_eq!(&restored.words[..9], &native.words[..9]);

        let inset = show(raster(1440, 1080, 5760), HD, 0);
        assert_eq!((inset.size, inset.words[1], inset.words[7]), (9, 240, 5760));
        let narrow = show(raster(1024, 768, 4096), HD, 0);
        assert_eq!(narrow.words[1], 240);
        assert_eq!(narrow.words[3], (1079 << 16) | 1439);
        let wide = show(raster(2560, 1080, 10240), HD, 1);
        assert_eq!(wide.words[1], 135 << 16);
        assert_eq!(wide.words[3], (809 << 16) | 1919);
        let half = show(raster(3840, 2160, 15360), HD, 0);
        assert_eq!(half.size, 16);
        assert_eq!(&half.words[10..13], &[0x0200_0000, 32767, 0x0200_0000]);
        assert_eq!(half.words[14], CONTEXT);
        let mixed = show(raster(1921, 1080, 7744), frame, 1);
        assert_eq!(mixed.size, 19);
        assert_eq!(mixed.words[18], END);
    }
}

#[test]
fn underscan() {
    let small = rect(96, 54, 1728, 972);
    for area in [
        rect(0, 0, 1920, 1080),
        rect(0, 0, 1728, 972),
        rect(96, 54, 1728, 970),
        rect(-96, 0, 2112, 1080),
        rect(960, 0, 0, 1080),
        Rect::default(),
    ] {
        assert_eq!(area.inset(1920, 1080).width, 0);
    }
    let base = [
        0x490c_c007,
        0,
        0xfff0,
        (1079 << 16) | 1919,
        0,
        0x0100_0801,
        0xabc0_0000,
        7680,
    ];
    let show = |source, area| desktop(&base, source, HD, 0, area);
    let native = show(Raster::EMPTY, small);
    assert_eq!(native.size, 18);
    assert_eq!(native.words[1], (54 << 16) | 96);
    assert_eq!(native.words[3], (971 << 16) | 1727);
    assert_eq!((native.words[4], native.words[8]), (base[3], 7680));

    let exact = show(raster(1728, 972, 6912), small);
    assert_eq!(exact.size, 9);
    assert_eq!(exact.words[1], native.words[1]);
    assert_eq!(exact.words[3], (971 << 16) | 1727);
    assert_eq!(exact.words[7], 6912);

    // Shrinking by more than 2:1 uses the whole output.
    let dense = show(raster(3840, 2160, 15360), small);
    assert_eq!((dense.words[1], dense.words[3]), (0, base[3]));
    let source = raster(1024, 768, 4096);
    let bars = show(source, Rect::default());
    let same = show(source, rect(240, 0, 1440, 1080));
    assert_eq!(bars.size, same.size);
    assert_eq!(
        &bars.words[..bars.size as usize],
        &same.words[..same.size as usize]
    );
}

#[test]
fn cursor_scaling() {
    let show = |area, address, control, port| {
        let mut plane = empty();
        let output = Output {
            width: 1920,
            height: 1080,
            port,
            filter: 0x690,
        };
        plane.cursor(area, rect(0, 0, 128, 128), output, address, control);
        plane
    };
    for port in 0..2 {
        for control in [0x490c_c007, 0x4900_c007] {
            let plane = show(rect(25, 30, 192, 192), 0x12_abc0_0000, control, port);
            assert_eq!(plane.size, 18);
            assert_eq!(plane.words[0], 0x5200_4007);
            assert_eq!(plane.words[1], (30 << 16) | 25);
            assert_eq!(plane.words[2], 0x2000_fff0);
            assert_eq!(plane.words[3], 0x00bf_00bf);
            assert_eq!(plane.words[4], 0x007f_007f);
            assert_eq!(plane.words[5], CONTEXT);
            assert_eq!(plane.words[6] & 255, 0x12);
            assert_eq!(&plane.words[7..10], &[0xabc0_0000, 512, port * 512 + 384]);
            assert_eq!(&plane.words[10..13], &[0x40aa_aa75, 0x40aa_aa75, CONTEXT]);
            assert_eq!(&plane.words[13..17], &[0x690; 4]);
            assert_eq!(plane.words[17], END);
        }
    }
    let clipped = show(rect(-3, -7, 192, 192), 0, 0x490c_c007, 0);
    assert_eq!(clipped.words[1], 0);
    assert_eq!(clipped.words[3], (184 << 16) | 188);
    assert_eq!(clipped.words[7], 4 * 512 + 4);
    let mixed = show(rect(1919, 1079, 256, 64), 0, 0x490c_c007, 0);
    assert_eq!((mixed.size, mixed.words[3]), (19, 0));
    assert_eq!(&mixed.words[11..13], &[0x0200_0000, 32767]);
}

#[test]
fn cursor_plane() {
    let place = |area: Rect| {
        let mut plane = empty();
        let output = Output {
            width: 10,
            height: 8,
            port: 0,
            filter: 0x690,
        };
        plane.cursor(
            area,
            rect(0, 0, area.width, area.height),
            output,
            0,
            0x490c_c007,
        );
        plane
    };
    let pos = place(rect(-2, 7, 4, 2));
    assert_eq!((pos.size, pos.words[0]), (9, 0x4900_c007));
    assert_eq!((pos.words[6], pos.words[1], pos.words[3]), (8, 7 << 16, 1));
    let edge = place(rect(9, -1, 128, 128));
    assert_eq!((edge.words[6], edge.words[7]), (512, 512));
    assert_eq!((edge.words[1], edge.words[3]), (9, 7 << 16));
    assert_eq!(place(rect(i32::MIN, 0, 128, 128)).size, 0);
    assert_eq!(place(rect(0, i32::MAX, 128, 128)).size, 0);
    assert_eq!(place(Rect::default()).size, 0);

    for a in 0..3 {
        for b in 0..3 {
            let bank = available(&[a, b, 0], 0, 1);
            assert!(bank < 3 && bank != a && bank != b);
        }
    }
}
