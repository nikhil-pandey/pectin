//! Native control-link boundary and CYW43455 image loading from
//! drivers/wifi/{wifi_cyw43455,cyw43455_firmware}.cpp at e15c9aa1.
#![allow(
    unsafe_code,
    reason = "XNU allocations, mapped image reads, Darwin logging and C++ control-link calls"
)]

use crate::backplane::{Backplane, CLOCK_CSR, Card, TCM_BASE};
use crate::boot_ffi::{board_mac, kpi_IOFreeData, kpi_IOMallocData};
use crate::firmware::{self, Descriptor};
use crate::sdio::BASE;
use crate::sdio_ffi::Radio;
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

// SAFETY: The station worker owns the radio, window and separate output.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_backplane_read(
    host: &mut Radio,
    card: &mut Card,
    address: u32,
    out: &mut MaybeUninit<u32>,
) -> bool {
    let Some(word) = (Backplane { host, card }).read32(address) else {
        return false;
    };
    out.write(word);
    true
}

// SAFETY: The worker supplies its initialized radio and matching window.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_backplane_write(
    host: &mut Radio,
    card: &mut Card,
    address: u32,
    value: u32,
) -> bool {
    Backplane { host, card }.write32(address, value).is_some()
}

// SAFETY: The worker lends the sole radio and window and a disjoint frame.
// Write sources are initialized including padding. Read buffers can be fresh.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_fifo(
    host: &mut Radio,
    card: &mut Card,
    write: bool,
    data: *mut u8,
    size: u32,
) -> bool {
    let bytes = if size == 0 {
        // Even an empty request selects the enumeration window.
        Payload::Read(&mut [])
    } else if data.is_null() {
        return false;
    } else if write {
        // SAFETY: The control link supplies exactly size readable bytes.
        Payload::Write(unsafe { slice::from_raw_parts(data, size as usize) })
    } else {
        // SAFETY: A failed request may initialize only a prefix of the frame.
        Payload::Read(unsafe { slice::from_raw_parts_mut(data.cast(), size as usize) })
    };
    Backplane { host, card }.fifo(bytes).is_some()
}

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

// SAFETY: The single worker owns the newly initialized or restarted radio
// and its fresh card state. Only a successful EROM publishes new cores.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_identify(
    host: &mut Radio,
    card: &mut Card,
    keep_alp: bool,
) -> bool {
    let Some(original) = host.read(1, CLOCK_CSR) else {
        return false;
    };
    let mut bus = Backplane { host, card };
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

// SAFETY: The worker supplies its identified card and the same 26B131
// firmware mapping and descriptor checked at boot, including the final
// padded word. The MAC and SDIO outputs are separate writable records.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_start_firmware(
    host: &mut Radio,
    card: &mut Card,
    mapping: &Mapping,
    descriptor: &Descriptor,
    mac: &mut MaybeUninit<[u8; 6]>,
    sdio: &mut MaybeUninit<u32>,
) -> bool {
    if descriptor.binary_bytes != 609309
        || descriptor.nvram_bytes != 2074
        || descriptor.clm_bytes != 2676
        || descriptor.crc32 != 0xce06ea3c
        || host.device != 0x4345
    {
        // SAFETY: Literal diagnostic without conversions.
        unsafe {
            log_words(
                c"[pectin:wifi] 7.45.265 assets and device 4345 required\n",
                &[],
            );
        }
        return false;
    }
    let Some(address) = board_mac() else {
        // SAFETY: Literal diagnostic without conversions.
        unsafe {
            log_words(c"[pectin:wifi] invalid or missing FDT wifi0 MAC\n", &[]);
        }
        return false;
    };
    mac.write(address);
    // SAFETY: Literal diagnostic without conversions.
    unsafe {
        log_words(c"[pectin:wifi] board Wi-Fi MAC verified from FDT\n", &[]);
    }
    let count = card.cores.d11_count;
    let base = card.cores.sdio.registers;
    let mut bus = Backplane { host, card };
    if bus.halt().is_none() {
        // SAFETY: The D11 count occupies one unsigned word.
        unsafe {
            log_words(
                c"[pectin:wifi] CR4 halt or EROM D11 discovery failed (D11 cores=%u)\n",
                &[count.into()],
            );
        }
        return false;
    }
    for index in 0..count {
        if bus.reset_phy(index).is_none() {
            // SAFETY: The D11 index occupies one unsigned word.
            unsafe {
                log_words(c"[pectin:wifi] D11%u reset failed\n", &[index.into()]);
            }
            return false;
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
    if ram == 0 || image.upload(&mut bus, ram, &address).is_none() {
        return false;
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
        return false;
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
        return false;
    }
    // SAFETY: Literal diagnostic without conversions.
    unsafe {
        log_words(
            c"[pectin:wifi] F2 ready, waiting for firmware mailbox\n",
            &[],
        );
    }
    sdio.write(base);
    true
}
