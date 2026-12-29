//! Decoder address plan. Native code retains all descriptors and table writes.
#![forbid(unsafe_code)]

use crate::submission::{MAX_FIFO, MAX_STREAMS};
use pectin_hevc_layout::{Buffers, Sizes, Window};

const FIFO_BYTES: u64 = MAX_FIFO as u64 * 8;
const ALL_FIFOS: u64 = FIFO_BYTES * MAX_STREAMS as u64;
const LEAF: u64 = 4096;
const HOST_PAGE: u64 = 16384;
const GUARD: u64 = 65536;
const RAM_END: u64 = 16 << 30;
const PTE_VALID: u32 = 1 << 28;

pub type Streams = [Window; MAX_STREAMS as usize];

// The driver supplies the admitted counts and each pin's byte length. Keep
// only a cursor on the kernel stack, even for a session with all 20 frames.
#[repr(C)]
pub struct Layout {
    pub at: u64,
    pub padding: u64,
    pub step: u32,
    pub streams: u32,
    pub frames: u32,
    pub stream_bytes: [u32; MAX_STREAMS as usize],
    pub tables: u32,
}

#[repr(u32)]
pub enum Descriptor {
    Done,
    Stream,
    Commands,
    Prediction,
    Coefficients,
    Frame,
    Motion,
}

#[repr(C)]
pub struct Mapping {
    pub start: u64,
    pub offset: u64,
    pub bytes: u64,
    pub descriptor: Descriptor,
    pub index: u32,
}

impl Layout {
    // A command window records the logical size. The IOMMU maps full 4 KiB
    // leaves and gives read-only buffers a further 16 KiB of kernel zeros.
    fn place(
        &mut self,
        descriptor: Descriptor,
        index: u32,
        offset: u64,
        size: u64,
    ) -> (Window, Mapping) {
        let start = self.at;
        let bytes = size.next_multiple_of(LEAF);
        let mut end = start + bytes;
        if matches!(descriptor, Descriptor::Stream | Descriptor::Commands) {
            self.padding = end;
            end += HOST_PAGE;
        }
        self.at = (end + GUARD).next_multiple_of(GUARD);
        self.step += 1;
        let window = Window { iova: start, size };
        let mapping = Mapping {
            start,
            offset,
            bytes,
            descriptor,
            index,
        };
        (window, mapping)
    }

    // Both passes traverse the same plan. Each native descriptor lookup and
    // page-table write finishes before the caller advances to the next step.
    pub fn next(
        &mut self,
        sizes: &Sizes,
        map: &mut Buffers,
        source: &mut Streams,
        fifo: &mut Streams,
    ) -> Mapping {
        if self.padding != 0 {
            return Mapping {
                start: core::mem::take(&mut self.padding),
                offset: ALL_FIFOS,
                bytes: HOST_PAGE,
                descriptor: Descriptor::Commands,
                index: 0,
            };
        }

        let index = self.step;
        if index < self.streams && index < MAX_STREAMS {
            let size = u64::from(self.stream_bytes[index as usize]);
            let (window, mapping) = self.place(Descriptor::Stream, index, 0, size);
            source[index as usize] = window;
            return mapping;
        }
        match index - self.streams {
            0 => {
                let (all, mapping) = self.place(Descriptor::Commands, 0, 0, ALL_FIFOS);
                for (i, window) in fifo.iter_mut().enumerate() {
                    window.iova = all.iova + i as u64 * FIFO_BYTES;
                    window.size = FIFO_BYTES;
                }
                mapping
            }
            1 => {
                let (window, mapping) =
                    self.place(Descriptor::Prediction, 0, 0, sizes.prediction.into());
                map.prediction = window;
                mapping
            }
            2 => {
                let (window, mapping) =
                    self.place(Descriptor::Coefficients, 0, 0, sizes.coefficients.into());
                map.coefficients = window;
                map.luma_pitch = sizes.luma_pitch;
                map.chroma_pitch = sizes.luma_pitch;
                map.motion_pitch = sizes.motion_pitch;
                mapping
            }
            step => {
                let frame = (step - 3) / 2;
                let slot = map
                    .slot
                    .get_mut(frame as usize)
                    .filter(|_| frame < self.frames);
                let Some(slot) = slot else {
                    self.tables = self.at.div_ceil(LEAF << 10) as u32;
                    return Mapping {
                        start: 0,
                        offset: 0,
                        bytes: 0,
                        descriptor: Descriptor::Done,
                        index: 0,
                    };
                };
                if (step - 3).is_multiple_of(2) {
                    let (window, mapping) =
                        self.place(Descriptor::Frame, frame, 0, sizes.output.into());
                    slot.luma = window;
                    let offset = u64::from(sizes.chroma_offset);
                    slot.chroma = Window {
                        iova: window.iova + offset,
                        size: window.size - offset,
                    };
                    mapping
                } else {
                    let size = u64::from(sizes.motion);
                    let offset = u64::from(frame) * size.next_multiple_of(HOST_PAGE);
                    let (window, mapping) = self.place(Descriptor::Motion, frame, offset, size);
                    slot.motion = window;
                    mapping
                }
            }
        }
    }
}

// A table needs only its first 4 KiB leaf. Buffer mappings validate the
// complete physical segment, even when the request ends within it.
pub fn segment(address: u64, length: u64, table: bool) -> u32 {
    if address == 0
        || !address.is_multiple_of(LEAF)
        || length < LEAF
        || address >= RAM_END
        || (!table && length > RAM_END - address)
    {
        return 0;
    }
    PTE_VALID | (address / LEAF) as u32
}
