//! WindowServer texture eligibility, plane sizes and backing selection.
//! Adapted from graphics/compositor/mfws_glue.inc at e00e009.
#![forbid(unsafe_code)]

// MFWS_FMT_* in graphics/compositor/mfws.h.
#[repr(i32)]
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Format {
    Bgra = 0,
    Rgba = 1,
    R8 = 2,
    Rg8 = 3,
    Xr10 = 4,
    Rgba16Float = 5,
    Xr10Alpha = 8,
    Xr10Opaque = 9,
    Rgba16Unorm = 10,
    Bgr10a2 = 11,
    CbYCrY = 12,
    YCbYCr = 13,
    TwoPlane = 14,
    X420 = 15,
    Rg16Uint = 16,
}

impl Format {
    pub(crate) fn from_metal(pixel: usize, target: bool) -> Option<Self> {
        use Format::*;
        Some(match pixel {
            80 | 81 => Bgra,
            70 | 71 => Rgba,
            554 | 555 => Xr10,
            550 | 551 => Xr10Opaque,
            115 => Rgba16Float,
            94 => Bgr10a2,
            63 => Rg16Uint,
            _ if target => return None,
            1 | 10 | 11 => R8,
            30 | 31 => Rg8,
            110 => Rgba16Unorm,
            241 | 562 => CbYCrY,
            240 | 501 => YCbYCr,
            505 => X420,
            500 | 502 | 503 => TwoPlane,
            _ => return None,
        })
    }

    fn chroma(self) -> bool {
        matches!(self, Self::TwoPlane | Self::X420)
    }

    fn bpp(self) -> u32 {
        use Format::*;
        match self {
            R8 | TwoPlane => 1,
            Rg8 | CbYCrY | YCbYCr | X420 => 2,
            Rgba16Float | Rgba16Unorm => 8,
            _ => 4,
        }
    }
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Admission {
    pub reason: u32,
    pub detail: u32,
}

// Draw rejections precede the surface query and therefore also its wait.
// Preserve precedence for an unsupported second plane on an aliased texture.
pub(crate) fn admit(
    pixel: usize,
    target: bool,
    present: bool,
    second: bool,
    alias: bool,
) -> Admission {
    let reason = if target { 13 } else { 15 }; // RVG_DST_OTHER / RVG_TEX_OTHER
    if !present {
        return Admission {
            reason,
            detail: 0x1000,
        };
    }
    let format = Format::from_metal(pixel, target);
    let detail = pixel as u32;
    if second && format != Some(Format::Xr10Opaque) && !format.is_some_and(Format::chroma) {
        Admission {
            reason,
            detail: 0x2000 | detail,
        }
    } else if !target && alias {
        Admission {
            reason,
            detail: 0x8000 | detail,
        }
    } else if format.is_none() {
        Admission {
            reason: if target { 12 } else { 14 },
            detail,
        } // RVG_DST_FMT / RVG_TEX_FMT
    } else {
        Admission::default()
    }
}

#[repr(C)]
pub(crate) struct Image {
    pub pixel: usize,
    pub width: usize,
    pub height: usize,
    pub pitch: usize,
    pub length: usize,
    pub chroma_width: usize,
    pub chroma_height: usize,
    pub second_pitch: usize,
    pub second_length: usize,
    pub second: bool,
    pub ordered: bool,
    pub target: bool,
    pub parent: bool,
}

#[repr(u8)]
#[derive(Clone, Copy, Default)]
pub(crate) enum Kind {
    #[default]
    Reject,
    Stage,
    Buffer,
    Texture,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Layout {
    pub bytes: usize,
    pub second_bytes: usize,
    pub stage_length: u32,
    pub format: i32,
    pub bpp: u32,
    pub why: u32,
    pub query: Kind,
    pub matrix: bool,
    pub chroma: bool,
    pub second: bool,
    pub target: bool,
}

impl Image {
    // Keep the original NSUInteger arithmetic. These sizes describe a
    // borrowed device allocation and never grant access to Rust memory.
    fn validate(&self) -> Result<Layout, u32> {
        if self.width == 0 || self.height == 0 || self.pitch == 0 || self.length == 0 {
            return Err(3);
        }
        let mut format = Format::from_metal(self.pixel, self.target).ok_or(4u32)?;
        let chroma = format.chroma();
        let rows = if chroma {
            self.chroma_height
        } else {
            self.height
        };
        let second_bytes = self.second_pitch.wrapping_mul(rows);
        if chroma {
            let pair = if format == Format::X420 { 4 } else { 2 };
            if !self.ordered
                || !self.second
                || self.chroma_width == 0
                || rows == 0
                || self.second_pitch < self.chroma_width.wrapping_mul(pair)
                || second_bytes > self.second_length
            {
                return Err(10);
            }
        } else if self.second {
            if format != Format::Xr10Opaque
                || self.second_pitch < self.width
                || second_bytes > self.second_length
            {
                return Err(2);
            }
            format = Format::Xr10Alpha;
        }
        let bpp = format.bpp();
        let bytes = self.pitch.wrapping_mul(self.height);
        if self.width.wrapping_mul(bpp as usize) > self.pitch || bytes > self.length {
            return Err(5);
        }
        let packed = matches!(format, Format::CbYCrY | Format::YCbYCr);
        if packed && (!self.ordered || self.width & 1 != 0) {
            return Err(9);
        }

        // Even a buffer-backed target publishes its layout and IOSurface
        // ID before failing. No device import is attempted for a buffer.
        let query = if !self.parent {
            Kind::Texture
        } else if self.target {
            Kind::Reject
        } else if self.second {
            Kind::Stage
        } else {
            Kind::Buffer
        };
        Ok(Layout {
            bytes,
            second_bytes,
            stage_length: self.length as u32,
            format: format as i32,
            bpp,
            why: 0,
            query,
            matrix: chroma || packed,
            chroma,
            second: self.second,
            target: self.target,
        })
    }

    pub(crate) fn layout(&self) -> Layout {
        self.validate().unwrap_or_else(|why| Layout {
            why,
            ..Layout::default()
        })
    }
}

#[repr(C)]
pub(crate) struct Storage {
    pub offset: usize,
    pub length: usize,
    pub base: usize,
    pub first: usize,
    pub second: usize,
    pub allocation: usize,
    pub root_length: usize,
    pub handle: u32,
    pub address: u32,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Binding {
    pub offset: u32,
    pub length: u32,
    pub second_offset: u32,
    pub why: u8,
    pub kind: Kind,
}

impl Layout {
    fn stage_or_reject(&self, why: u8) -> Binding {
        if self.target {
            Binding {
                why,
                ..Binding::default()
            }
        } else {
            Binding {
                length: self.stage_length,
                kind: Kind::Stage,
                ..Binding::default()
            }
        }
    }

    pub(crate) fn bind(&self, storage: &Storage) -> Binding {
        let mapped = storage.handle != 0 && storage.address != 0;
        match self.query {
            Kind::Reject | Kind::Stage => return self.stage_or_reject(6),
            Kind::Buffer => {
                if !mapped
                    || storage.offset & 3 != 0
                    || storage.offset.wrapping_add(self.bytes) > storage.length
                {
                    return self.stage_or_reject(6);
                }
                return Binding {
                    offset: storage.offset as u32,
                    length: storage.length as u32,
                    kind: Kind::Buffer,
                    ..Binding::default()
                };
            }
            Kind::Texture if !mapped => return self.stage_or_reject(7),
            Kind::Texture => {}
        }

        let Storage {
            first,
            second,
            base,
            length,
            ..
        } = *storage;
        let (offset, length, second_offset) = if self.second {
            if base == 0
                || first < base
                || second < first
                || (first - base) & 3 != 0
                || (second - base).wrapping_add(self.second_bytes) > length
            {
                return self.stage_or_reject(2);
            }
            (first - base, length, second - first)
        } else if base != 0 && first > base {
            let offset = first - base;
            if offset & 3 != 0 || offset.wrapping_add(self.bytes) > length {
                return self.stage_or_reject(6);
            }
            (offset, length, 0)
        } else {
            // The texture view shares its root's BO. An invalid view fails
            // without overwriting the caller's reason, even for a source.
            let capacity = if storage.allocation != 0 {
                storage.allocation
            } else {
                storage.root_length
            };
            if storage.offset > capacity || self.bytes > capacity - storage.offset {
                return Binding::default();
            }
            (storage.offset, capacity, 0)
        };
        Binding {
            offset: offset as u32,
            length: length as u32,
            second_offset: second_offset as u32,
            why: 0,
            kind: Kind::Texture,
        }
    }
}
