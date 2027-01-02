//! Rectangles and triangle indices shared by scanout damage and draw coverage.
#![forbid(unsafe_code)]

#[derive(Clone, Copy, Default)]
#[repr(C)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub struct Rect {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Rect>() == 16 && align_of::<Rect>() == 4);
    assert!(offset_of!(Rect, x0) == 0 && offset_of!(Rect, y0) == 4);
    assert!(offset_of!(Rect, x1) == 8 && offset_of!(Rect, y1) == 12);
};

pub type Point = [f32; 2];

// Access only the fields used by this operation. Inactive attributes and
// rejected vertices need not contain initialized floats.
#[repr(C)]
pub(crate) struct Vertex {
    pub(crate) xy: Point,
    pub(crate) uv: Point,
    unused: [f32; 6],
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Vertex>() == 40 && align_of::<Vertex>() == 4);
    assert!(offset_of!(Vertex, xy) == 0 && offset_of!(Vertex, uv) == 8);
};

pub fn triangles(count: usize, strip: bool) -> impl Iterator<Item = [usize; 3]> {
    let n = if strip {
        count.saturating_sub(2)
    } else {
        count / 3
    };
    (0..n).map(move |i| {
        let start = if strip { i } else { i * 3 };
        [start, start + 1, start + 2]
    })
}
