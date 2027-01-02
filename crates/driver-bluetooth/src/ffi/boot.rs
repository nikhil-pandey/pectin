//! CYW43455 pin setup, firmware mapping and 16550A I/O during cold startup.
//! Matches drivers/bluetooth/bluetooth_cyw43455.cpp at 6f63e730.
use super::uart::{Service, uptime_us};
use crate::boot::{self, Failure};
use crate::hcd;
use core::ffi::{c_char, c_void};
use pectin_kernel_iokit::Mapping;

type Object = *mut c_void;

// SAFETY: These declarations match the 26B131 bindings in darwin_abi.hpp.
unsafe extern "C" {
    fn kpi_IOBSDRegistryEntryForDeviceTree(path: *const c_char) -> Object;
    fn kpi_IORegistryEntry_copyProperty(entry: Object, name: *const c_char) -> Object;
    fn kpi_OSMetaClassBase_metaCast(object: Object, name: *const c_char) -> Object;
    fn kpi_OSData_getLength(data: Object) -> u32;
    fn kpi_OSData_getBytesNoCopy(data: Object) -> *const u8;
    fn kpi_OSObject_release(object: Object);
    fn kpi_ml_io_map(physical: u64, bytes: u64) -> usize;
    fn kpi_IOSleep(ms: u32);
}

fn valid_handoff() -> bool {
    // SAFETY: Both lookups return retained objects. Release the entry as
    // soon as the property is retained. The checked OSData bytes remain
    // borrowed only during validation, before the matching release.
    unsafe {
        let entry = kpi_IOBSDRegistryEntryForDeviceTree(c"/chosen".as_ptr());
        if entry.is_null() {
            return false;
        }
        let data = kpi_IORegistryEntry_copyProperty(entry, c"pi5-bluetooth-hcd".as_ptr());
        kpi_OSObject_release(entry);
        if data.is_null() {
            return false;
        }
        let valid = if kpi_OSMetaClassBase_metaCast(data, c"OSData".as_ptr()).is_null() {
            false
        } else {
            let bytes = kpi_OSData_getBytesNoCopy(data);
            kpi_OSData_getLength(data) == 24
                && !bytes.is_null()
                && hcd::valid_descriptor(&*bytes.cast::<[u8; 24]>())
        };
        kpi_OSObject_release(data);
        valid
    }
}

// SAFETY: The bring-up thread supplies its own initialized IoMapping. It
// only lends the result to upload after this function validates the CRC.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_map_hcd(image: &mut Mapping) -> bool {
    if !valid_handoff()
        || !image.map(hcd::ADDRESS.into(), hcd::SIZE as usize, |start, length| {
            // SAFETY: The page plan covers only the fixed Stage 1 reservation.
            unsafe { kpi_ml_io_map(start, length) }
        })
    {
        return false;
    }
    // SAFETY: The mapped pages cover the entire padded last word. Both
    // the CRC and firmware readers use aligned offsets within this image.
    let crc = pectin_platform_firmware::radio::firmware_crc32(
        |off| unsafe { image.read32(off as usize) },
        hcd::SIZE,
    );
    if crc != hcd::CRC32 {
        return false;
    }
    // SAFETY: Two 32-bit unsigned arguments match the verified handoff log.
    unsafe {
        log!(
            c"[pectin:bluetooth] HCD handoff verified (bytes=%u crc32=%08x)\n",
            hcd::SIZE,
            crc
        )
    };
    true
}

struct Controller<'a>(&'a Mapping);

impl boot::Controller for Controller<'_> {
    fn read(&self, offset: u32) -> u32 {
        // SAFETY: Only the boot transport constructs this controller and
        // selects aligned 16550A words in its live 64-byte register window.
        unsafe { self.0.read32(offset as usize) }
    }

    fn write(&self, offset: u32, value: u32) {
        // SAFETY: UARTA is mapped and the startup thread still owns it.
        unsafe { self.0.write32(offset as usize, value) }
    }

    fn now(&self) -> u64 {
        uptime_us()
    }

    fn delay_us(&self, us: u32) {
        pectin_kernel_iokit::delay_us(us)
    }

    fn sleep_ms(&self, ms: u32) {
        // SAFETY: Firmware upload always runs on the sleepable bring-up thread.
        unsafe { kpi_IOSleep(ms) }
    }

    fn failed(&self, error: Failure) {
        // SAFETY: Only the ROM failure takes arguments, both register words.
        unsafe {
            match error {
                Failure::RomReset => log!(
                    c"[pectin:bluetooth] CYW43455 ROM HCI_Reset failed (LSR=0x%x MSR=0x%x)\n",
                    self.read(0x14),
                    self.read(0x18)
                ),
                Failure::Minidriver => {
                    log!(c"[pectin:bluetooth] BCM_DOWNLOAD_MINIDRIVER (0xfc2e) failed\n")
                }
                Failure::FirmwareReset => {
                    log!(c"[pectin:bluetooth] Post-firmware HCI_Reset failed at 115200\n")
                }
                Failure::OperationalBaud => log!(
                    c"[pectin:bluetooth] Failed to switch CYW43455 operational baud to 3000000\n"
                ),
                Failure::Verification => {
                    log!(c"[pectin:bluetooth] HCI_Reset verification failed at 3000000 baud\n")
                }
            }
        }
    }

    fn ready(&self, baud: u32) {
        // SAFETY: One unsigned baud rate matches the format.
        unsafe {
            log!(
                c"[pectin:bluetooth] CYW43455 ROM ready (download baud=%u)\n",
                baud
            )
        };
    }

    fn truncated(&self, record: u32, offset: u32) {
        // SAFETY: Both arguments are unsigned words.
        unsafe {
            log!(
                c"[pectin:bluetooth] HCD truncated at rec=%u off=%u\n",
                record,
                offset
            )
        };
    }

    fn rejected(&self, record: u32, opcode: u16, length: u8) {
        // SAFETY: Promote opcode and length to words for the variadic call.
        unsafe {
            log!(
                c"[pectin:bluetooth] HCD record %u (op=0x%04x len=%u) failed\n",
                record,
                u32::from(opcode),
                u32::from(length)
            )
        };
    }

    fn version(&self, record_count: u32, hci: u8, revision: u16, manufacturer: u16, lmp: u16) {
        // SAFETY: The fixed format receives six promoted unsigned words.
        unsafe {
            log!(c"[pectin:bluetooth] CYW43455 firmware live (%u records, %u B): HCI=0x%02x rev=0x%04x mfr=0x%04x LMP_sub=0x%04x\n",
            record_count, hcd::SIZE, u32::from(hci), u32::from(revision), u32::from(manufacturer), u32::from(lmp))
        };
    }

    fn address(&self, bytes: &[u8; 6]) {
        let [a, b, c, d, e, f] = bytes.map(u32::from);
        // SAFETY: Six promoted octets match the address format in wire order.
        unsafe {
            log!(
                c"[pectin:bluetooth] BD_ADDR=%02x:%02x:%02x:%02x:%02x:%02x\n",
                a,
                b,
                c,
                d,
                e,
                f
            )
        };
    }
}

unsafe fn replace(region: &Mapping, offset: usize, mask: u32, value: u32) {
    // SAFETY: The boot thread selects aligned pinctrl or GIO words within
    // each mapped window. Preserve all bits belonging to the other pins.
    unsafe {
        let old = region.read32(offset);
        region.write32(offset, (old & !mask) | (value & mask));
    }
}

// SAFETY: The native thread lends permanent initialized mappings before
// interrupt registration. GPIOs 24–27 select UARTA, GPIO 29 remains GPIO.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_pins(service: *const Service, d0: bool) {
    // SAFETY: Both revisions map 64 bytes. Only RX and CTS get pull-ups.
    unsafe {
        let pins = &(*service).pinctrl;
        if d0 {
            replace(pins, 0x08, 0x00f0_ffff, 0x4444);
            replace(pins, 0x14, 0x000f_f000, (2 << 14) | (2 << 18));
        } else {
            replace(pins, 0x0c, 0x00f0_ffff, 0x4443);
            replace(pins, 0x24, 0x0000_03fc, (2 << 4) | (2 << 8));
        }
    }
}

// SAFETY: The bring-up thread owns the mapped GIO and UART and supplies
// the verified HCD from pectin_bluetooth_map_hcd through both attempts.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_upload(service: *const Service, image: &Mapping) -> bool {
    const BT_ON: u32 = 1 << 29;
    // SAFETY: GIO bank 0 controls BT_ON. Select push-pull, drive low for
    // 50 ms and let the controller start for 150 ms after asserting power.
    unsafe {
        let gpio = &(*service).gpio;
        replace(gpio, 0, BT_ON, 0);
        replace(gpio, 4, BT_ON, 0);
        replace(gpio, 8, BT_ON, 0);
        kpi_IOSleep(50);
        replace(gpio, 4, BT_ON, BT_ON);
        kpi_IOSleep(150);
        boot::upload(
            &Controller(&(*service).uart),
            |off| image.read32(off as usize),
            hcd::SIZE,
        )
    }
}

// SAFETY: The same thread lends its six initialized address bytes after
// mailbox and Ethernet lookup, still before UART interrupt registration.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_finish(
    service: *const Service,
    mac: &[u8; 6],
    found: bool,
) -> bool {
    // SAFETY: The initialized UART window remains exclusively owned here.
    unsafe { boot::finish(&Controller(&(*service).uart), *mac, found) }
}
