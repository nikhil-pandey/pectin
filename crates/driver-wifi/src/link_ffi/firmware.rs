//! CYW43455 startup, regulatory data and diagnostic probe from
//! drivers/wifi/cyw43455_firmware.cpp at 93214c84.
use super::{Active, Transport, Worker};
use crate::backplane_ffi;
use crate::boot_ffi;
use crate::dat1_ffi::{self, Filter, Registration};
use crate::firmware::Descriptor;
use core::mem::MaybeUninit;
use pectin_kernel_iokit::{Mapping, log_words};

// SAFETY: The worker owns the initialized or restarted host and fresh card
// state. A successful EROM read publishes the discovered core records.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_identify(transport: &mut Transport, keep_alp: bool) -> bool {
    backplane_ffi::identify(transport.split().1, keep_alp)
}

impl Active<'_> {
    fn version_matches(&mut self, mac: &[u8; 6]) -> bool {
        let mut version = [0; 128];
        let mut address = [0; 6];
        if self
            .query(262, Some(c"ver"), &mut version[..127], true, &[])
            .is_none()
            || !self.get(c"cur_etheraddr", &mut address)
        {
            return false;
        }
        // Stop at the first non-printable byte, including the reserved
        // terminator. Only a complete version in that prefix is accepted.
        let Some(end) = version
            .iter_mut()
            .find(|byte| !(b' '..=b'~').contains(byte))
        else {
            return false;
        };
        *end = 0;
        // SAFETY: The version is NUL-terminated within its stack buffer.
        unsafe { log_words(c"[pectin:wifi] BCDC ver: %s\n", &[version.as_ptr() as u64]) }
        const EXPECTED: &[u8] = b"7.45.265";
        let prefix = version.split(|byte| *byte == 0).next().unwrap_or_default();
        if !prefix.windows(EXPECTED.len()).any(|word| word == EXPECTED) || address != *mac {
            // SAFETY: Literal diagnostic without conversions.
            unsafe {
                log_words(
                    c"[pectin:wifi] firmware version or board MAC mismatch\n",
                    &[],
                )
            }
            return false;
        }
        // SAFETY: Literal diagnostic without conversions.
        unsafe {
            log_words(
                c"[pectin:wifi] BCDC cur_etheraddr matches firmware FDT\n",
                &[],
            )
        }
        true
    }

    /// # Safety
    /// Keep the verified image mapping, including the final padded
    /// word of the CLM section, live for the entire download.
    unsafe fn load_clm(&mut self, image: &Mapping, descriptor: &Descriptor) -> bool {
        const CHUNK: u32 = 400;
        let base = descriptor.binary_bytes + descriptor.nvram_bytes;
        let mut buffer = [0u8; 12 + CHUNK as usize];
        let mut position = 0;
        while position < descriptor.clm_bytes {
            let remaining = descriptor.clm_bytes - position;
            let size = remaining.min(CHUNK);
            let flags =
                0x1000u16 | u16::from(position == 0) << 1 | u16::from(size == remaining) << 2;
            buffer[..2].copy_from_slice(&flags.to_le_bytes());
            buffer[2..4].copy_from_slice(&2u16.to_le_bytes());
            buffer[4..8].copy_from_slice(&size.to_le_bytes());
            // Handler v1 leaves the four CRC bytes zero.
            // SAFETY: The verified image includes the whole CLM section.
            // Each bounded chunk fits after the 12-byte download header.
            unsafe {
                boot_ffi::copy(
                    image,
                    base + position,
                    buffer[12..].as_mut_ptr().cast(),
                    size,
                )
            }
            let Some(command) = buffer.get(..12 + size as usize) else {
                return false;
            };
            if !self.iovar(c"clmload", command) {
                let mut status = [0; 4];
                if self.get(c"clmload_status", &mut status) {
                    // SAFETY: One unsigned word holds the firmware result.
                    unsafe {
                        log_words(
                            c"[pectin:wifi] CLM firmware status=%u\n",
                            &[u32::from_le_bytes(status).into()],
                        )
                    }
                }
                return false;
            }
            position += CHUNK;
        }
        // SAFETY: One unsigned word holds the CLM byte count.
        unsafe {
            log_words(
                c"[pectin:wifi] CLM accepted (bytes=%u)\n",
                &[descriptor.clm_bytes.into()],
            )
        }
        true
    }

    /// # Safety
    /// The worker owns this new controller and its identified host. The
    /// mapping covers the entire descriptor and the final aligned word.
    unsafe fn start_radio(
        &mut self,
        image: &Mapping,
        descriptor: &Descriptor,
        mac: &mut MaybeUninit<[u8; 6]>,
    ) -> bool {
        let (_, bus) = self.transport().split();
        // SAFETY: The station holds its validated mapping throughout startup.
        let Some(sdio) = (unsafe { backplane_ffi::upload(bus, image, descriptor, mac) }) else {
            return false;
        };
        // SAFETY: The newly uploaded radio retains both stable bus records
        // and owns the transfer buffers until its destructor runs.
        if !unsafe { self.transport().ready(sdio) } {
            // SAFETY: Literal diagnostic without conversions.
            unsafe {
                log_words(
                    c"[pectin:wifi] SDPCM firmware-ready handshake failed\n",
                    &[],
                )
            }
            return false;
        }
        // SAFETY: A successful upload wrote the six-byte board address and
        // checked the binary, NVRAM and CLM sizes in this live mapping.
        unsafe { self.version_matches(mac.assume_init_ref()) && self.load_clm(image, descriptor) }
    }

    fn probe_scan(&mut self, irq: bool) -> bool {
        let host = self.transport().split().1.host;
        // Give the optional radio-off-at-exit check its own deadline.
        host.begin_probe();
        let mut filter = Filter::default();
        let mut registration = Registration::default();
        let address = &raw mut filter;
        let controller = host.bus.controller();
        // SAFETY: The filter stays at this address until release disables
        // and unregisters the handler. The separate controller mapping
        // belongs to the host, which outlives this whole probe.
        let ready =
            !irq || unsafe { dat1_ffi::start(address, &mut registration, host, controller) };
        // SAFETY: No exclusive reference is formed after publication. The
        // interrupt and worker share only this filter and its latch lock.
        let shared = unsafe { &*address };
        let success = if !ready {
            // SAFETY: Literal diagnostic without conversions.
            unsafe { log_words(c"[pectin:wifi] SDIO2 DAT1 setup failed\n", &[]) }
            false
        } else if !self.probe_passive(irq.then_some((shared, &mut registration))) {
            // SAFETY: Literal diagnostic without conversions.
            unsafe { log_words(c"[pectin:wifi] passive scan probe failed\n", &[]) }
            false
        } else {
            true
        };
        // SAFETY: As in the DAT1 destructor, every path releases even a
        // partially initialized registration before dropping filter storage.
        unsafe { dat1_ffi::release(shared, &registration, self.transport().split().1.host) }
        success
    }
}

// SAFETY: The station owns the identified host, mapped firmware and
// independent six-byte output through the synchronous startup sequence.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_start_radio(
    worker: Worker,
    image: &Mapping,
    descriptor: &Descriptor,
    mac: &mut MaybeUninit<[u8; 6]>,
) -> bool {
    // SAFETY: The station holds both the controller and validated image.
    unsafe { Active::new(&worker).start_radio(image, descriptor, mac) }
}

// SAFETY: The diagnostic owner pins the host and card until the probe
// returns. The original mapping and validated descriptor remain live.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_probe_radio(
    worker: Worker,
    image: &Mapping,
    descriptor: &Descriptor,
    scan: bool,
    irq: bool,
) -> bool {
    let mut active = Active::new(&worker);
    let mut mac = MaybeUninit::uninit();
    // SAFETY: The probe has a fresh controller and an exclusive MAC slot.
    if !unsafe { active.start_radio(image, descriptor, &mut mac) } {
        return false;
    }
    !scan || active.probe_scan(irq)
}
