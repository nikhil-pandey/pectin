//! Fixed-function render passes from graphics/metal/renderer/pass.h at ae766158.
//! Retains Cam396's Project Malum credit for the fixed renderer.
//! Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
#![forbid(unsafe_code)]

use pectin_graphics_layout::Grid;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Target {
    pub(crate) address: u32,
    pub(crate) handle: u32,
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) pitch: usize,
    pub(crate) clear: u32,
    pub(crate) load: bool,
    pub(crate) depth: bool,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Window {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[repr(C)]
pub(crate) struct Tiles {
    pub columns: u32,
    pub rows: u32,
    pub grid: Grid,
}

impl Target {
    pub(crate) fn valid(&self) -> bool {
        // V3D 7.1 uses 16-bit dimensions, a 20-bit byte stride and a 32-bit
        // device address. Check the host dimensions before narrowing them.
        if self.address == 0
            || !(1..=65535).contains(&self.width)
            || !(1..=65535).contains(&self.height)
            || self.pitch < 4 * self.width
            || self.pitch >= 1 << 20
            || !self.pitch.is_multiple_of(4)
        {
            return false;
        }
        let last_row = u64::from(self.address) + (self.height - 1) as u64 * self.pitch as u64;
        last_row + 4 * self.width as u64 - 1 <= u64::from(u32::MAX)
    }

    pub(crate) fn same_storage(&self, other: &Self) -> bool {
        self.address == other.address
            && self.handle == other.handle
            && self.width == other.width
            && self.height == other.height
            && self.pitch == other.pitch
    }

    pub(crate) fn clip(&self, window: Window) -> Window {
        let x = window.x as usize;
        let y = window.y as usize;
        if x >= self.width || y >= self.height {
            return Window::default();
        }
        Window {
            width: (window.width as usize).min(self.width - x) as u32,
            height: (window.height as usize).min(self.height - y) as u32,
            ..window
        }
    }

    pub(crate) fn tiles(&self) -> Tiles {
        let columns = self.width.div_ceil(64) as u32;
        let rows = self.height.div_ceil(64) as u32;
        Tiles {
            columns,
            rows,
            grid: Grid::new(columns, rows, 256),
        }
    }
}

// Only the native packet writer needs the command buffer pointers.
#[repr(C)]
pub(crate) struct Submission {
    pub binning: u32,
    pub rendering: u32,
    pub indirect: u32,
    pub vertices: u32,
    pub bcl_start: u32,
    pub bcl_bytes: u32,
    pub rcl_start: u32,
    pub rcl_bytes: u32,
    pub tiles: u32,
    pub tile_bytes: u32,
    pub tile_state: u32,
    pub draws: u32,
    pub vertex_bytes: u32,
    pub dependency_count: u32,
}

// PectinClJob and PectinClBatch in drivers/gpu/jobs.h.
#[repr(C)]
#[derive(Default)]
pub(crate) struct Job {
    pub bcl_start: u32,
    pub bcl_end: u32,
    pub rcl_start: u32,
    pub rcl_end: u32,
    pub qma: u32,
    pub qms: u32,
    pub qts: u32,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Batch {
    pub cl: Job,
    pub pre_sync_count: u32,
    pub post_sync_count: u32,
    pub pre_sync_handles: [u32; 32],
    pub post_sync_handles: [u32; 4],
}

impl Submission {
    pub(crate) fn batch(&self, target: &Target, dependencies: &[u32; 28]) -> Batch {
        let mut batch = Batch::default();
        // A pass with no draws still synchronizes the binning buffer, but
        // submits only the rendering list and the tile pool.
        if self.draws != 0 {
            batch.cl.bcl_start = self.bcl_start;
            batch.cl.bcl_end = self.bcl_start.wrapping_add(self.bcl_bytes);
        }
        batch.cl.rcl_start = self.rcl_start;
        batch.cl.rcl_end = self.rcl_start.wrapping_add(self.rcl_bytes);
        batch.cl.qma = self.tiles;
        batch.cl.qms = self.tile_bytes;
        batch.cl.qts = self.tile_state;

        let handles = &mut batch.pre_sync_handles;
        handles[..3].copy_from_slice(&[self.binning, self.rendering, self.indirect]);
        let mut count = 3;
        if self.vertex_bytes != 0 {
            handles[count] = self.vertices;
            count += 1;
        }
        if target.handle != 0 {
            if target.load {
                handles[count] = target.handle;
                count += 1;
            }
            batch.post_sync_handles[0] = target.handle;
            batch.post_sync_count = 1;
        }
        // The optional vertex and load handles take priority when the full
        // dependency list would exceed the user client's 32 input slots.
        let extra = (self.dependency_count as usize)
            .min(dependencies.len())
            .min(handles.len() - count);
        handles[count..count + extra].copy_from_slice(&dependencies[..extra]);
        batch.pre_sync_count = (count + extra) as u32;
        batch
    }
}
