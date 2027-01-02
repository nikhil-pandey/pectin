//! Scanout sequence from tests/graphics/test_damage.c at 93653ac9.
use super::{Damage, Rect, Rectangles, Vertices, draw};
use core::mem::MaybeUninit;

#[test]
fn scanout_damage() {
    const W: u32 = 4096;
    const H: u32 = 2160;
    const SIZE: [u32; 2] = [W, H];
    // SAFETY: The native table starts in zeroed static storage. Every field
    // is an integer or a bool, with zero denoting an invalid surface.
    let mut table: Damage = unsafe { core::mem::zeroed() };
    let mut boxes: Rectangles = [MaybeUninit::new([i32::MIN; 4]); 96];
    assert_eq!(table.take(1, SIZE, 5, false, &mut boxes), -1);
    assert_eq!(table.take(1, SIZE, 5, false, &mut boxes), 0);
    table.region(1, SIZE, [4095, 2159, W, H]);
    table.region(1, SIZE, [0, 0, W, 64]);
    assert_eq!(table.take(1, SIZE, 5, false, &mut boxes), 2);
    // SAFETY: take initialized the two reported rectangles.
    let pair = unsafe { boxes[..2].assume_init_ref() };
    assert_eq!(pair[0], [0, 0, W as i32, 64]);
    assert_eq!(pair[1], [3968, 2112, W as i32, H as i32]);

    let xy = [4., 4., 28., 4., 4., 28.];
    let triangle = Vertices {
        xy: xy.as_ptr(),
        stride: 2,
        valid: core::ptr::null(),
        count: 3,
        strip: false,
    };
    let clip = Rect {
        x0: 0,
        y0: 0,
        x1: W as i32,
        y1: H as i32,
    };
    // SAFETY: The three initialized XY pairs remain live for this call.
    unsafe { draw(&mut table, 1, SIZE, clip, triangle) };
    for pass in 0..2 {
        // A conversion may consume damage between submission and completion.
        table.region(1, SIZE, [128, 0, 256, 64]);
        assert_eq!(table.take(1, SIZE, 5, false, &mut boxes), 1);
        // SAFETY: take initialized the single reported rectangle.
        let rect = unsafe { boxes[0].assume_init() };
        assert_eq!((rect[0], rect[2]), (pass * 128, 256));
    }
    table.region(1, SIZE, [0, 0, W + 1, 1]);
    assert_eq!(table.take(1, SIZE, 5, false, &mut boxes), -1);
    table.region(1, SIZE, [0, 0, 0, 0]);
    assert_eq!(table.take(1, SIZE, 5, false, &mut boxes), -1);
    table.region(1, [W - 1, H], [0, 0, 1, 1]);
    assert_eq!(table.take(1, SIZE, 5, false, &mut boxes), -1);
    table.invalidate(1);
    assert_eq!(table.take(1, SIZE, 5, false, &mut boxes), -1);
    assert_eq!(table.take(1, SIZE, 6, false, &mut boxes), -1);
    assert_eq!(table.take(1, SIZE, 6, true, &mut boxes), -1);
    assert_eq!(table.take(1, [W / 2, H], 6, false, &mut boxes), -1);
}
