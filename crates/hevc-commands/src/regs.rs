//! Validate all DMA windows before generating either phase's register writes.

#![forbid(unsafe_code)]

use crate::abi::{
    Buffers, MAX_REFS, MAX_SLOTS, PHASE1_WRITES, PHASE2_WRITES, Picture, Slot, Status, Window,
    Write,
};
use core::mem::MaybeUninit;
use pectin_hevc_layout::stripe_samples;

impl Window {
    fn fits(&self, need: u64) -> bool {
        self.iova.is_multiple_of(64)
            && (0x10000..1 << 32).contains(&self.iova)
            && self.size != 0
            && self.size >= need
            && self.size <= (1 << 32) - self.iova
    }

    // Both windows have already been checked against the 32-bit address space.
    fn apart(&self, other: &Self) -> bool {
        self.iova + self.size <= other.iova || other.iova + other.size <= self.iova
    }

    fn base(&self) -> u32 {
        (self.iova >> 6) as u32
    }
}

fn write(reg: u32, value: u32) -> MaybeUninit<Write> {
    MaybeUninit::new(Write { reg, value })
}

fn planes(reg: u32, slot: &Slot, buffers: &Buffers) -> [MaybeUninit<Write>; 4] {
    [
        write(reg, slot.luma.base()),
        write(reg + 4, buffers.luma_pitch / 64),
        write(reg + 8, slot.chroma.base()),
        write(reg + 12, buffers.chroma_pitch / 64),
    ]
}

pub(crate) fn registers(
    picture: &Picture,
    buffers: &Buffers,
    one: &mut [MaybeUninit<Write>; PHASE1_WRITES],
    two: &mut [MaybeUninit<Write>; PHASE2_WRITES],
) -> Result<(), Status> {
    let output = buffers
        .slot
        .get(usize::from(picture.slot))
        .ok_or(Status::Argument)?;
    let rows = u64::from(picture.ctb_rows);
    if usize::from(picture.ref_count) > MAX_REFS
        || picture.commands == 0
        || rows == 0
        || !matches!(picture.depth, 8 | 10)
    {
        return Err(Status::Argument);
    }

    let width = u32::from(picture.width);
    let height = u64::from(picture.height);
    let columns = width.div_ceil(stripe_samples(u32::from(picture.depth)));
    let luma_tail = height * 128;
    let chroma_tail = height * 64;
    if (buffers.luma_pitch | buffers.chroma_pitch | buffers.motion_pitch) & 63 != 0
        || u64::from(buffers.luma_pitch) < luma_tail
        || u64::from(buffers.chroma_pitch) < chroma_tail
        || buffers.motion_pitch < width
        || !buffers.fifo.fits(u64::from(picture.commands) * 8)
        || !buffers.bitstream.fits(1)
        || !buffers.prediction.fits(64 * rows)
        || !buffers.coefficients.fits(64 * rows)
    {
        return Err(Status::Address);
    }
    // Keep the C unsigned subtraction for a zero width, even though the driver
    // rejects it earlier in hfe_sizes and hfe_check_fifo.
    let preceding = u64::from(columns.wrapping_sub(1));
    let luma = u64::from(buffers.luma_pitch) * preceding + luma_tail;
    let chroma = u64::from(buffers.chroma_pitch) * preceding + chroma_tail;
    let motion = u64::from(buffers.motion_pitch) * height.div_ceil(64) * 4;

    // The hardware reads all sixteen entries, including the repeated padding.
    let mut seen = 1_u32 << picture.slot;
    for (i, &index) in picture.ref_slot.iter().enumerate() {
        if usize::from(index) >= MAX_SLOTS
            || (i < usize::from(picture.ref_count) && index == picture.slot)
        {
            return Err(Status::Argument);
        }
        seen |= 1 << index;
    }
    for (i, slot) in buffers.slot.iter().enumerate() {
        if seen & (1 << i) != 0 && (!slot.luma.fits(luma) || !slot.chroma.fits(chroma)) {
            return Err(Status::Address);
        }
    }
    let collocated = if picture.has_collocated != 0 {
        if picture.collocated >= picture.ref_count {
            return Err(Status::Argument);
        }
        let index = picture.ref_slot[usize::from(picture.collocated)];
        Some(&buffers.slot[usize::from(index) & (MAX_SLOTS - 1)].motion)
    } else {
        None
    };
    let written = (picture.write_motion != 0).then_some(&output.motion);
    if written.is_some_and(|w| !w.fits(motion)) || collocated.is_some_and(|w| !w.fits(motion)) {
        return Err(Status::Address);
    }

    // SAND interleaves luma and chroma. Only those two output spans may overlap.
    let destinations = [
        Some(&buffers.prediction),
        Some(&buffers.coefficients),
        Some(&output.luma),
        Some(&output.chroma),
        written,
    ];
    for (i, destination) in destinations.iter().enumerate() {
        let Some(window) = destination else { continue };
        if !window.apart(&buffers.fifo)
            || !window.apart(&buffers.bitstream)
            || collocated.is_some_and(|w| !window.apart(w))
        {
            return Err(Status::Address);
        }
        for (other, prior) in destinations.iter().take(i).flatten().enumerate() {
            if !(i == 3 && other == 2) && !window.apart(prior) {
                return Err(Status::Address);
            }
        }
        for (index, slot) in buffers.slot.iter().enumerate() {
            if index != usize::from(picture.slot)
                && seen & (1 << index) != 0
                && (!window.apart(&slot.luma) || !window.apart(&slot.chroma))
            {
                return Err(Status::Address);
            }
        }
    }

    let prediction_pitch = (buffers.prediction.size / rows / 64) as u32;
    let coefficient_pitch = (buffers.coefficients.size / rows / 64) as u32;
    *one = [
        write(0x50, buffers.prediction.base()),
        write(0x54, prediction_pitch),
        write(0x58, buffers.coefficients.base()),
        write(0x5c, coefficient_pitch),
        write(0x70, picture.commands),
        write(0x6c, buffers.fifo.base()), // FIFO base starts phase one.
    ];
    // The second list consists of four-write groups, one per reference plus
    // two each for setup and completion. Keep all lengths fixed for the kernel.
    let (groups, _) = two.as_chunks_mut::<4>();
    groups[0] = [
        write(0x8000, buffers.prediction.base()),
        write(0x8004, prediction_pitch),
        write(0x8008, buffers.coefficients.base()),
        write(0x800c, coefficient_pitch),
    ];
    groups[1] = planes(0x8018, output, buffers);
    for (i, &index) in picture.ref_slot.iter().enumerate() {
        // Every index was validated above. Keep its bound visible to codegen.
        let slot = &buffers.slot[usize::from(index) & (MAX_SLOTS - 1)];
        groups[2 + i] = planes(0x9000 + 16 * i as u32, slot, buffers);
    }
    groups[2 + MAX_REFS] = [
        write(0x8014, picture.config2),
        write(0x802c, u32::from(picture.height) << 16 | width),
        write(0x8040, picture.poc as u32),
        write(0x803c, buffers.motion_pitch / 64),
    ];
    groups[3 + MAX_REFS] = [
        write(0x8038, collocated.map_or(0, Window::base)),
        write(0x8034, buffers.motion_pitch / 64),
        write(0x8030, written.map_or(0, Window::base)),
        write(0x8010, u32::from(picture.ctb_rows)), // Row count starts phase two.
    ];
    Ok(())
}
