//! Native control-link boundary and CYW43455 image loading from
//! drivers/wifi/{wifi_cyw43455,cyw43455_firmware}.cpp at e15c9aa1.
#![allow(
    unsafe_code,
    reason = "XNU allocations, mapped image reads and Darwin logging"
)]

use crate::backplane::{Backplane, CLOCK_CSR, Card, TCM_BASE};
use crate::boot_ffi::{board_mac, kpi_IOFreeData, kpi_IOMallocData};
use crate::firmware::{self, Descriptor};
use crate::sdio::BASE;
use crate::sdio_host::Payload;
use core::mem::MaybeUninit;
use core::slice;
use pectin_kernel_iokit::{Mapping, log_words};
use pectin_platform_firmware::radio;

const CHUNK: usize = 4096;
const _: () = {
    assert!(size_of::<Card>() == 56 && align_of::<Card>() == 4);
    assert!(core::mem::offset_of!(Card, window) == 0 && core::mem::offset_of!(Card, cores) == 4);
};

fn identity(bus: &mut Backplane<'_>) -> Option<()> {
    let id = bus.read32(BASE)?;
    let chip = id & 0xffff;
    let revision = (id >> 16) & 15;
    let interconnect = id >> 28;
    // SAFETY: Four 32-bit fields occupy four Darwin variadic words.
    unsafe {
        log_words(
            c"[pectin:wifi] chipcommon id=%04x rev=%u interconnect=%u (raw=%08x)\n",
            &[chip.into(), revision.into(), interconnect.into(), id.into()],
        );
    }
    if chip != 0x4345 || revision != 6 || interconnect != 1 {
        return None;
    }
    let erom = bus.read32(BASE + 0xfc);
    if erom.and_then(|address| bus.enumerate(address)).is_none() {
        // SAFETY: A failed pointer read leaves the logged address zero.
        unsafe {
            log_words(
                c"[pectin:wifi] unreadable or incomplete AI EROM (PA=%08x)\n",
                &[erom.unwrap_or(0).into()],
            );
        }
        return None;
    }
    let cores = &bus.card.cores;
    let arm = &cores.arm_cr4;
    let sdio = &cores.sdio;
    // SAFETY: Each register or revision occupies one log word.
    unsafe {
        log_words(
            c"[pectin:wifi] EROM CR4 rev=%u regs=%08x wrapper=%08x SDIO rev=%u regs=%08x wrapper=%08x\n",
            &[
                arm.revision.into(),
                arm.registers.into(),
                arm.wrapper.into(),
                sdio.revision.into(),
                sdio.registers.into(),
                sdio.wrapper.into(),
            ],
        );
    }
    Some(())
}

// Only a successful EROM read publishes the discovered cores.
pub(super) fn identify(mut bus: Backplane<'_>, keep_alp: bool) -> bool {
    let Some(original) = bus.host.read(1, CLOCK_CSR) else {
        return false;
    };
    let identified = bus.request_alp().is_some() && identity(&mut bus).is_some();
    if (!identified || !keep_alp) && bus.host.write(1, CLOCK_CSR, original & 0x3f).is_none() {
        // SAFETY: Literal diagnostic without conversions.
        unsafe {
            log_words(
                c"[pectin:wifi] failed to restore backplane clock request\n",
                &[],
            );
        }
        return false;
    }
    if !identified {
        // SAFETY: Literal diagnostic without conversions.
        unsafe {
            log_words(c"[pectin:wifi] ALP/backplane identification failed\n", &[]);
        }
    }
    identified
}

fn verify(
    bus: &mut Backplane<'_>,
    address: u32,
    data: &[u8],
    readback: &mut [MaybeUninit<u8>],
) -> Option<()> {
    let out = readback.get_mut(..data.len())?;
    if bus.transfer(address, Payload::Write(data)).is_some()
        && bus.transfer(address, Payload::Read(out)).is_some()
    {
        // SAFETY: Each successful PIO or DMA read filled its full subrange.
        // Compare only bytes from the completed request.
        let actual = unsafe { out.assume_init_ref() };
        if data.iter().zip(actual).all(|(a, b)| a == b) {
            return Some(());
        }
    }
    // SAFETY: Two unsigned words for the address and length.
    unsafe {
        log_words(
            c"[pectin:wifi] TCM write/readback failed (address=%08x bytes=%u)\n",
            &[address.into(), data.len() as u64],
        );
    }
    None
}

// The caller retains a verified mapping for every aligned word, including
// the last word of the handoff. No slice is created over device memory.
struct Image<'a> {
    mapping: &'a Mapping,
    descriptor: &'a Descriptor,
}

impl Image<'_> {
    fn word(&self, offset: u32) -> u32 {
        // SAFETY: The private image reader supplies aligned offsets only
        // within the binary and NVRAM portions of the validated mapping.
        unsafe { self.mapping.read32(offset as usize) }
    }

    fn upload(&self, bus: &mut Backplane<'_>, ram: u32, mac: &[u8; 6]) -> Option<()> {
        // SAFETY: One temporary allocation backs two disjoint 4096-byte
        // buffers. The inner operation cannot retain either slice.
        unsafe {
            let pointer = kpi_IOMallocData(2 * CHUNK);
            if pointer.is_null() {
                return None;
            }
            let scratch = slice::from_raw_parts_mut(pointer, 2 * CHUNK);
            let (data, readback) = scratch.split_at_mut(CHUNK);
            let result = self.write_image(bus, ram, mac, data, readback);
            kpi_IOFreeData(pointer, 2 * CHUNK);
            result
        }
    }

    fn write_image(
        &self,
        bus: &mut Backplane<'_>,
        ram: u32,
        mac: &[u8; 6],
        scratch: &mut [MaybeUninit<u8>],
        readback: &mut [MaybeUninit<u8>],
    ) -> Option<()> {
        let binary = self.descriptor.binary_bytes;
        let input = scratch.get_mut(..self.descriptor.nvram_bytes as usize)?;
        radio::copy_bytes(|off| self.word(off), binary, input);
        // SAFETY: The mapped reader copied the entire NVRAM template.
        let vars = firmware::nvram(readback, unsafe { input.assume_init_ref() }, mac).unwrap_or(0);
        // F1 pads code to whole words. The NVRAM token must end exactly at
        // the top of RAM, without overlapping the last padded code word.
        if vars == 0 || vars > ram || ((binary + 3) & !3) > ram - vars {
            // SAFETY: Three u32 sizes match the three unsigned conversions.
            unsafe {
                log_words(
                    c"[pectin:wifi] NVRAM invalid or image exceeds TCM (bin=%u nvram=%u ram=%u)\n",
                    &[binary.into(), vars.into(), ram.into()],
                );
            }
            return None;
        }
        let packed = readback.get(..vars as usize)?;
        // SAFETY: nvram initializes the prefix through the token on success.
        let packed = unsafe { packed.assume_init_ref() };
        verify(bus, TCM_BASE + ram - vars, packed, scratch)?;
        for offset in (0..binary).step_by(CHUNK) {
            let part = ((binary - offset) as usize).min(CHUNK);
            let length = (part + 3) & !3;
            let padded = scratch.get_mut(..length)?;
            let (code, tail) = padded.split_at_mut_checked(part)?;
            radio::copy_bytes(|off| self.word(off), offset, code);
            tail.fill(MaybeUninit::new(0));
            // SAFETY: The reader filled code and the remaining bytes are zero.
            let bytes = unsafe { padded.assume_init_ref() };
            verify(bus, TCM_BASE + offset, bytes, readback)?;
        }
        // SAFETY: Both sizes are unsigned log words.
        unsafe {
            log_words(
                c"[pectin:wifi] TCM readback verified (bin=%u packed_nvram=%u)\n",
                &[binary.into(), vars.into()],
            );
        }
        Some(())
    }
}

// Verify the exact production bundle and device before consulting the
// firmware tree for the board address sent in this upload.
pub(super) fn firmware_address(device: u16, descriptor: &Descriptor) -> Option<[u8; 6]> {
    if descriptor.binary_bytes != 609309
        || descriptor.nvram_bytes != 2074
        || descriptor.clm_bytes != 2676
        || descriptor.crc32 != 0xce06ea3c
        || device != 0x4345
    {
        // SAFETY: Literal diagnostic without conversions.
        unsafe {
            log_words(
                c"[pectin:wifi] 7.45.265 assets and device 4345 required\n",
                &[],
            );
        }
        return None;
    }
    let Some(address) = board_mac() else {
        // SAFETY: Literal diagnostic without conversions.
        unsafe {
            log_words(c"[pectin:wifi] invalid or missing FDT wifi0 MAC\n", &[]);
        }
        return None;
    };
    Some(address)
}

/// # Safety
/// The mapping and descriptor must be the verified firmware pair from
/// boot, covering the entire image including its final padded word. Pass
/// the address returned by firmware_address for this device and image.
pub(super) unsafe fn upload(
    mut bus: Backplane<'_>,
    mapping: &Mapping,
    descriptor: &Descriptor,
    address: &[u8; 6],
) -> Option<u32> {
    // SAFETY: Literal diagnostic without conversions.
    unsafe {
        log_words(c"[pectin:wifi] board Wi-Fi MAC verified from FDT\n", &[]);
    }
    let count = bus.card.cores.d11_count;
    let base = bus.card.cores.sdio.registers;
    if bus.halt().is_none() {
        // SAFETY: The D11 count occupies one unsigned word.
        unsafe {
            log_words(
                c"[pectin:wifi] CR4 halt or EROM D11 discovery failed (D11 cores=%u)\n",
                &[count.into()],
            );
        }
        return None;
    }
    for index in 0..count {
        if bus.reset_phy(index).is_none() {
            // SAFETY: The D11 index occupies one unsigned word.
            unsafe {
                log_words(c"[pectin:wifi] D11%u reset failed\n", &[index.into()]);
            }
            return None;
        }
    }
    let ram = bus.tcm_size().unwrap_or(0);
    // SAFETY: The three unsigned fields match the count, base and size.
    unsafe {
        log_words(
            c"[pectin:wifi] CR4 halted, D11 cores=%u, TCM base=%08x bytes=%u\n",
            &[count.into(), TCM_BASE.into(), ram.into()],
        );
    }
    let image = Image {
        mapping,
        descriptor,
    };
    if ram == 0 || image.upload(&mut bus, ram, address).is_none() {
        return None;
    }
    let vector = image.word(0);
    if bus.release(vector).is_none() {
        // SAFETY: Literal diagnostic without conversions.
        unsafe {
            log_words(
                c"[pectin:wifi] CR4 vector verification or release failed\n",
                &[],
            );
        }
        return None;
    }
    // SAFETY: The vector occupies one unsigned word.
    unsafe {
        log_words(
            c"[pectin:wifi] CR4 released (resetvec=%08x)\n",
            &[vector.into()],
        );
    }
    if bus.enable_fifo(base).is_none() {
        // SAFETY: Literal diagnostic without conversions.
        unsafe {
            log_words(c"[pectin:wifi] HT clock or F2 setup failed\n", &[]);
        }
        return None;
    }
    // SAFETY: Literal diagnostic without conversions.
    unsafe {
        log_words(
            c"[pectin:wifi] F2 ready, waiting for firmware mailbox\n",
            &[],
        );
    }
    Some(base)
}
