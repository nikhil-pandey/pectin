//! Track changes since each IOSurface's last conversion to the display buffer.
#![forbid(unsafe_code)]

use crate::geometry::{Point, Rect};
use core::mem::MaybeUninit;

pub(crate) const MAX_RECTS: usize = 96;

// Each bit covers one 1080p BGRA supertile. The last row can be partial.
const CELL_WIDTH: u32 = 128;
const CELL_HEIGHT: u32 = 64;
const ROWS: usize = 34;

#[repr(C)]
struct Surface {
    id: u32,
    width: u32,
    height: u32,
    seed: u32,
    valid: bool,
    last_use: u64,
    rows: [u32; ROWS],
}

#[repr(C)]
pub struct Damage {
    surfaces: [Surface; 12],
    sequence: u64,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Surface>() == 168 && align_of::<Surface>() == 8);
    assert!(offset_of!(Surface, id) == 0 && offset_of!(Surface, width) == 4);
    assert!(offset_of!(Surface, height) == 8 && offset_of!(Surface, seed) == 12);
    assert!(offset_of!(Surface, valid) == 16 && offset_of!(Surface, last_use) == 24);
    assert!(offset_of!(Surface, rows) == 32);
    assert!(size_of::<Damage>() == 2024 && align_of::<Damage>() == 8);
    assert!(offset_of!(Damage, surfaces) == 0 && offset_of!(Damage, sequence) == 2016);
    assert!(MAX_RECTS == 96);
};

pub type Rectangles = [MaybeUninit<[i32; 4]>; MAX_RECTS];

pub fn trackable(id: u32, width: u32, height: u32) -> bool {
    id != 0
        && (1..=u32::BITS * CELL_WIDTH).contains(&width)
        && (1..=ROWS as u32 * CELL_HEIGHT).contains(&height)
}

impl Surface {
    // Callers supply a nonempty half-open rectangle clipped to this surface.
    fn record(&mut self, x0: u32, y0: u32, x1: u32, y1: u32) {
        let first = x0 / CELL_WIDTH;
        let last = (x1 - 1) / CELL_WIDTH;
        let mask = (u32::MAX << first) & (u32::MAX >> (31 - last));
        for row in y0 / CELL_HEIGHT..=(y1 - 1) / CELL_HEIGHT {
            self.rows[row as usize] |= mask;
        }
    }

    // Emit contiguous runs from left to right, coalescing only identical rows.
    fn rectangles(&self, out: &mut Rectangles) -> i32 {
        let rows = self.height.div_ceil(CELL_HEIGHT) as usize;
        let mut count = 0;
        let mut row = 0;
        while row < rows {
            let mask = self.rows[row];
            let mut end = row + 1;
            while end < rows && self.rows[end] == mask {
                end += 1;
            }
            let mut col = 0;
            while col < u32::BITS && mask >> col != 0 {
                if mask & (1 << col) == 0 {
                    col += 1;
                    continue;
                }
                let start = col;
                while col < u32::BITS && mask & (1 << col) != 0 {
                    col += 1;
                }
                let Some(rect) = out.get_mut(count) else {
                    return -1;
                };
                rect.write([
                    (start * CELL_WIDTH) as i32,
                    (row as u32 * CELL_HEIGHT) as i32,
                    (col * CELL_WIDTH).min(self.width) as i32,
                    (end as u32 * CELL_HEIGHT).min(self.height) as i32,
                ]);
                count += 1;
            }
            row = end;
        }
        count as i32
    }
}

fn clipped_triangle(clip: Rect, points: impl Iterator<Item = Point>) -> Rect {
    let (mut x0, mut y0) = (1e30_f32, 1e30_f32);
    let (mut x1, mut y1) = (-1e30_f32, -1e30_f32);
    for [x, y] in points {
        if !(x.abs() < 1e6 && y.abs() < 1e6) {
            // Non-finite or far-off coordinates dirty the whole clip.
            return clip;
        }
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    // Truncate toward zero before adding the rasterization margin.
    Rect {
        x0: (x0 as i32 - 2).max(clip.x0),
        y0: (y0 as i32 - 2).max(clip.y0),
        x1: (x1 as i32 + 2).min(clip.x1),
        y1: (y1 as i32 + 2).min(clip.y1),
    }
}

impl Damage {
    fn find(&mut self, id: u32) -> Option<&mut Surface> {
        self.surfaces.iter_mut().find(|s| id != 0 && s.id == id)
    }

    pub fn invalidate(&mut self, id: u32) {
        if let Some(surface) = self.find(id) {
            surface.valid = false;
        }
    }

    fn writable(&mut self, id: u32, size: [u32; 2]) -> Option<&mut Surface> {
        let surface = self.find(id)?;
        if size != [surface.width, surface.height] {
            surface.valid = false;
        }
        surface.valid.then_some(surface)
    }

    // The linked render compiler reports stores directly through this method.
    #[cfg(any(test, not(feature = "comparison")))]
    pub fn region(&mut self, id: u32, size: [u32; 2], [x0, y0, x1, y1]: [u32; 4]) {
        let Some(surface) = self.writable(id, size) else {
            return;
        };
        if x0 >= x1 || y0 >= y1 || x1 > surface.width || y1 > surface.height {
            surface.valid = false;
        } else {
            surface.record(x0, y0, x1, y1);
        }
    }

    pub fn draw(
        &mut self,
        id: u32,
        size: [u32; 2],
        mut clip: Rect,
        triangles: impl Iterator<Item = impl Iterator<Item = Point>>,
    ) {
        let Some(surface) = self.writable(id, size) else {
            return;
        };
        clip.x0 = clip.x0.max(0);
        clip.y0 = clip.y0.max(0);
        clip.x1 = clip.x1.min(surface.width as i32);
        clip.y1 = clip.y1.min(surface.height as i32);
        for triangle in triangles {
            let Rect { x0, y0, x1, y1 } = clipped_triangle(clip, triangle);
            if x0 < x1 && y0 < y1 {
                surface.record(x0 as u32, y0 as u32, x1 as u32, y1 as u32);
            }
        }
    }

    // Return -1 for a full conversion. Start recording the next picture before
    // the caller drops the lock, including after rectangle overflow.
    pub fn take(
        &mut self,
        id: u32,
        [width, height]: [u32; 2],
        seed: u32,
        fresh: bool,
        out: &mut Rectangles,
    ) -> i32 {
        if !trackable(id, width, height) {
            return -1;
        }
        self.sequence = self.sequence.wrapping_add(1);
        let last_use = self.sequence;
        let surface = match self.find(id) {
            Some(surface) => surface,
            None => {
                let [first, rest @ ..] = &mut self.surfaces;
                let mut oldest = first;
                for candidate in rest {
                    if candidate.last_use < oldest.last_use {
                        oldest = candidate;
                    }
                }
                oldest.valid = false;
                oldest
            }
        };
        let count = if surface.valid
            && !fresh
            && surface.width == width
            && surface.height == height
            && surface.seed == seed
        {
            surface.rectangles(out)
        } else {
            -1
        };
        *surface = Surface {
            id,
            width,
            height,
            seed,
            valid: true,
            last_use,
            rows: [0; ROWS],
        };
        count
    }
}
