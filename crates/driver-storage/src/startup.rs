//! Startup media and board configuration from drivers/storage/boot_device.cpp
//! at fc81d365. PCI matching can borrow the FDT before root selection.
#![allow(
    unsafe_code,
    reason = "XNU objects, immutable boot state and native storage consumers"
)]

mod root;
#[cfg(not(native_bootdev_host))]
mod sys;
mod tree;
#[cfg(native_bootdev_host)]
use crate::bootdev_host::kpi as sys;
#[cfg(not(native_bootdev_host))]
use pectin_kernel_iokit::log_words as log;
#[cfg(native_bootdev_host)]
use sys::log;

use crate::{boot, firmware::Firmware};
use core::ffi::{CStr, c_char, c_void};
use core::ptr;
use pectin_driver_power::LedConfig;
use pectin_driver_sensors::FanConfig;
use pectin_platform_rp1::{BoardSettings, Header};
pub use root::{publish_boot_uuid, root_matching, root_resolved};
pub use tree::usb_interrupts;

type Object = *mut c_void;

struct Retained(Object);
impl Retained {
    fn owned(object: Object) -> Option<Self> {
        if object.is_null() {
            None
        } else {
            Some(Self(object))
        }
    }

    fn chosen() -> Option<Self> {
        // SAFETY: The registry lookup returns an owned entry or null.
        Self::owned(unsafe { sys::kpi_IOBSDRegistryEntryForDeviceTree(c"/chosen".as_ptr()) })
    }

    fn property(&self, key: &CStr) -> Option<Self> {
        // SAFETY: Only retained registry entries call this method.
        Self::owned(unsafe { sys::kpi_IORegistryEntry_copyProperty(self.0, key.as_ptr()) })
    }

    unsafe fn set(&self, key: &CStr, data: *const u8, len: u32) -> bool {
        // SAFETY: The caller supplies len initialized bytes. The registry
        // takes its own reference before the temporary OSData is released.
        unsafe {
            let Some(bytes) = Self::owned(sys::kpi_OSData_withBytes(data.cast(), len)) else {
                return false;
            };
            sys::kpi_IORegistryEntry_setPropObj(self.0, key.as_ptr(), bytes.0)
        }
    }
}
impl Drop for Retained {
    fn drop(&mut self) {
        // SAFETY: Each non-null reference from a copy or retain is owned once.
        unsafe { sys::kpi_OSObject_release(self.0) }
    }
}

struct State {
    record: Firmware,
    valid: bool,
    fan: FanConfig,
    led: LedConfig,
    ports: Header,
    settings: BoardSettings,
}

// SAFETY: All fields admit zero (including the LED Off and None variants
// and a null target pointer). The kernel provides this storage in BSS.
static mut STATE: State = unsafe { core::mem::zeroed() };

fn state() -> &'static State {
    let record = &raw const STATE;
    // SAFETY: initialize has exclusive access before any consumer starts.
    // No method mutates the record or linked nodes after publication.
    unsafe { &*record }
}

/// # Safety
/// Call once before publishing any services that read startup state. The
/// only earlier PCI queries map the firmware separately and do not access STATE.
pub unsafe fn initialize() {
    // SAFETY: The startup thread owns the record and its linked nodes. All
    // diagnostic strings and property data live through the synchronous calls.
    unsafe {
        let record = &raw mut STATE;
        let storage = &mut *record;
        if let Err(why) = tree::read(storage) {
            log(
                c"[pectin:boot] firmware device tree unavailable: %s\n",
                &[why.as_ptr() as u64],
            );
        }
        let record = &mut storage.record;
        let platform = sys::kpi_IOService_getPlatform();
        if !platform.is_null() {
            if record.have_rsts {
                sys::kpi_IORegistryEntry_setPropU64(
                    platform,
                    c"Pi5ResetStatus".as_ptr(),
                    record.rsts.into(),
                    32,
                );
            }
            if record.have_power_reset {
                sys::kpi_IORegistryEntry_setPropU64(
                    platform,
                    c"Pi5PowerReset".as_ptr(),
                    record.power_reset.into(),
                    32,
                );
            }
        }
        let origin = |present: bool| {
            if present {
                c"from firmware"
            } else {
                c"not given"
            }
        };
        log(
            c"[pectin:boot] last reset: PM_RSTS=0x%x (%s) power_reset=0x%x (%s)\n",
            &[
                record.rsts.into(),
                origin(record.have_rsts).as_ptr() as u64,
                record.power_reset.into(),
                origin(record.have_power_reset).as_ptr() as u64,
            ],
        );
        if record.have_boot_mode {
            let part = if record.have_partition {
                record.partition
            } else {
                0
            };
            log(
                c"[pectin:boot] firmware booted from %s (boot-mode %u), boot partition %u\n",
                &[
                    boot::mode_name(record.boot_mode).as_ptr() as u64,
                    record.boot_mode.into(),
                    part.into(),
                ],
            );
        } else if storage.valid {
            log(
                c"[pectin:boot] firmware device tree has no /chosen/bootloader boot-mode\n",
                &[],
            );
        }
        if record.have_usb {
            log(c"[pectin:boot] firmware USB boot device: usb-version %u, root-hub-port %u, route 0x%x, lun %u\n",&[record.usb_version.into(),record.usb_port.into(),record.usb_route.into(),record.usb_lun.into()]);
        }
        if record.record_malformed {
            log(
                c"[pectin:boot] cmdline.txt root=PARTUUID= is not a GPT partition GUID; ignored\n",
                &[],
            );
        }
        if record.recorded {
            record.recorded = root::install(record);
            let result = if record.recorded {
                c"root-matching installed (rd= is not used)"
            } else {
                c"NOT installed"
            };
            log(c"[pectin:boot] startup partition recorded on the boot partition: PARTUUID=%s -> %s\n",&[record.text.as_ptr() as u64,result.as_ptr() as u64]);
        } else {
            log(
                c"[pectin:boot] no startup partition recorded, using rd=\n",
                &[],
            );
        }
    }
}

pub fn ports() -> &'static Header {
    &state().ports
}
pub fn activity_led() -> LedConfig {
    state().led
}
pub fn cooling() -> &'static FanConfig {
    &state().fan
}
pub fn charge() -> Option<&'static u32> {
    let settings = &state().settings;
    settings.have_rtc_charge.then_some(&settings.rtc_charge_uv)
}
pub fn usb() -> bool {
    let record = &state().record;
    record.have_boot_mode && record.boot_mode == 4
}

pub(crate) fn recorded() -> Option<&'static [u8; 16]> {
    let record = &state().record;
    record.recorded.then_some(&record.gpt)
}
pub(crate) fn early(apfs: bool, holds_root: bool) -> bool {
    let record = &state().record;
    let mode = if record.have_boot_mode {
        record.boot_mode
    } else {
        0
    };
    boot::publish_sd(mode, record.recorded, apfs, holds_root)
}
pub(crate) fn audio(port: u32, channel: u32) -> Option<&'static crate::firmware::HdmiAudioNode> {
    let storage = state();
    if !storage.valid {
        return None;
    }
    storage.record.audio_route(port, channel)
}

// SAFETY: The SD driver reads the immutable, boot-owned GPT identifier.
#[unsafe(no_mangle)]
extern "C" fn pectin_boot_gpt_uuid() -> *const u8 {
    recorded().map_or(ptr::null(), |uuid| uuid.as_ptr())
}

// SAFETY: SD passes two scalar partition flags.
#[unsafe(no_mangle)]
extern "C" fn pectin_boot_publish_sd(apfs: bool, holds_root: bool) -> bool {
    early(apfs, holds_root)
}

// SAFETY: The NVMe driver requests the recorded link speed, defaulting
// to Gen 2 as in platform/bcm2712/pcie.hpp.
#[unsafe(no_mangle)]
extern "C" fn pectin_boot_pcie1_speed() -> u32 {
    match state().settings.pcie1_speed {
        0 => 2,
        speed => speed,
    }
}

// SAFETY: The native audio driver lends a writable request word for the
// call. Its selected compatible string lives for the boot.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_boot_hdmi_audio(
    port: u32,
    channel: u32,
    request: &mut u32,
) -> *const c_char {
    let Some(node) = audio(port, channel) else {
        return ptr::null();
    };
    *request = node.dma_request;
    node.compatible.as_ptr().cast()
}

// SAFETY: Ethernet supplies either null or six exclusive output bytes.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_boot_ethernet_mac(out: Option<&mut [u8; 6]>) -> bool {
    let storage = state();
    let Some(out) = out else { return false };
    if !storage.valid || !storage.record.have_eth_mac {
        return false;
    }
    boot::copy_field(out, &storage.record.eth_mac);
    true
}
