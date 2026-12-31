//! Display snapshots and scanout geometry from graphics/metal/renderer/display.h and device.m.

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Mode {
    pub generation: u64,
    pub width: u32,
    pub height: u32,
    pub pitch: u32,
    pub size: u32,
    pub white: u32,
}

fn nonzero_word(value: u64) -> Option<u32> {
    u32::try_from(value).ok().filter(|word| *word != 0)
}

impl Mode {
    fn from_info([generation, width, height, pitch, size, white]: [u64; 6]) -> Option<Self> {
        let mode = Self {
            generation,
            width: nonzero_word(width)?,
            height: nonzero_word(height)?,
            pitch: nonzero_word(pitch)?,
            size: nonzero_word(size)?,
            white: white as u32,
        };
        // Both BGRA8 and BGR10A2 need one word per pixel. Rows may be padded.
        (pitch >= 4 * width && size >= mode.bytes()).then_some(mode)
    }

    fn bytes(self) -> u64 {
        u64::from(self.pitch) * u64::from(self.height)
    }

    pub fn same_buffers(self, other: Self) -> bool {
        // Desktop white can change without replacing either buffer.
        self.generation == other.generation
            && self.width == other.width
            && self.height == other.height
            && self.pitch == other.pitch
            && self.size == other.size
    }

    fn gpu(self, [handle, address, size]: [u64; 3]) -> Option<(u32, u32)> {
        if size < self.bytes() {
            return None;
        }
        Some((nonzero_word(handle)?, nonzero_word(address)?))
    }
}

pub(crate) enum Refresh<Mapping> {
    Current {
        white: u32,
    },
    Replaced {
        mode: Mode,
        cpu: Mapping,
        handle: u32,
        address: u32,
    },
}

/// The kernel reuses existing mappings. Ending even a rejected mapping by
/// memory type could revoke a buffer that a presenter is still writing.
pub(crate) trait Display {
    type Mapping;
    fn info(&self) -> Option<[u64; 6]>;
    fn gpu(&self) -> Option<[u64; 3]>;
    fn map(&self, back: bool) -> Option<(Self::Mapping, u64)>;

    fn back(&self, mode: Mode, front_mapped: bool, back_mapped: bool) -> Option<Self::Mapping> {
        if back_mapped || !front_mapped {
            return None;
        }
        let (cpu, size) = self.map(true)?;
        (size >= mode.bytes() && Mode::from_info(self.info()?)?.same_buffers(mode)).then_some(cpu)
    }

    fn refresh(&self, current: Option<Mode>) -> Option<Refresh<Self::Mapping>> {
        let mode = Mode::from_info(self.info()?)?;
        if current.is_some_and(|previous| previous.same_buffers(mode)) {
            return Some(Refresh::Current { white: mode.white });
        }
        let (cpu, size) = self.map(false)?;
        if size < mode.bytes() {
            return None;
        }
        let (handle, address) = self.gpu().and_then(|gpu| mode.gpu(gpu)).unwrap_or_default();
        // A modeset can race either map. Publish only after both calls.
        Mode::from_info(self.info()?)?
            .same_buffers(mode)
            .then_some(Refresh::Replaced {
                mode,
                cpu,
                handle,
                address,
            })
    }
}

#[repr(C)]
pub(crate) struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

pub(crate) fn fit(source_width: usize, source_height: usize, width: u32, height: u32) -> Rect {
    let mut rect = Rect {
        x: 0,
        y: 0,
        width,
        height,
    };
    if source_width == 0 || source_height == 0 || width == 0 || height == 0 {
        return rect;
    }
    let w = source_width as u64;
    let h = source_height as u64;
    let lhs = w.wrapping_mul(u64::from(height));
    let rhs = h.wrapping_mul(u64::from(width));
    if lhs < rhs {
        rect.width = ((lhs.wrapping_add(h >> 1) / h) as u32).clamp(1, width);
        rect.x = (width - rect.width) >> 1;
    } else if lhs > rhs {
        rect.height = ((rhs.wrapping_add(w >> 1) / w) as u32).clamp(1, height);
        rect.y = (height - rect.height) >> 1;
    }
    rect
}
