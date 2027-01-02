//! The checked Darwin arm64 interface to drivers/storage/boot_device.cpp.
//! The driver owns the boot state and its target list for this invocation.

use core::ffi::{CStr, c_char, c_void};
use core::mem::offset_of;
use pectin_driver_block::gpt::Partitions;

#[repr(C)]
struct Ports {
    reserved: u32,
    conflict: u32,
    clock: u32,
    i2c: u32,
    spi: [u32; 2],
    uarts: u8,
    flow: u8,
    valid: bool,
    interrupt_map: bool,
    targets: *const Target,
}

#[repr(C)]
struct Target {
    next: *const Target,
    compatible: [u8; 64],
    hz: u32,
    address: u8,
    mode: u8,
    spi: bool,
}

// platform/bcm2712/{header_config,rp1_targets}.hpp check the C++ records.
const _: () = {
    assert!(size_of::<Ports>() == 40 && align_of::<Ports>() == 8);
    assert!(offset_of!(Ports, i2c) == 12 && offset_of!(Ports, spi) == 16);
    assert!(offset_of!(Ports, targets) == 32);
    assert!(size_of::<Target>() == 80 && align_of::<Target>() == 8);
    assert!(offset_of!(Target, next) == 0 && offset_of!(Target, compatible) == 8);
    assert!(offset_of!(Target, hz) == 72 && offset_of!(Target, address) == 76);
    assert!(offset_of!(Target, mode) == 77 && offset_of!(Target, spi) == 78);
};

// SAFETY: These are the existing pectin::bootdev namespace functions from
// boot_device.hpp. They are noexcept and take scalars or pointers. The
// Darwin C++ ABI passes the three reference arguments/results as pointers.
unsafe extern "C" {
    #[link_name = "_ZN6pectin7bootdev4initEv"]
    fn initialize();
    #[link_name = "_ZN6pectin7bootdev5portsEv"]
    fn ports() -> *const Ports;
    #[link_name = "_ZN6pectin7bootdev17has_recorded_rootEv"]
    fn has_recorded_root() -> bool;
    #[link_name = "_ZN6pectin7bootdev21rtc_charge_microvoltsERj"]
    fn rtc_charge_microvolts(value: *mut u32) -> bool;
    #[link_name = "_ZN6pectin7bootdev16hdmi_audio_routeEjjRj"]
    fn hdmi_audio_route(port: u32, channel: u32, request: *mut u32) -> *const c_char;
    #[link_name = "_ZN6pectin7bootdev24copy_root_media_matchingEPcm"]
    fn copy_root_media_matching(label: *mut c_char, size: usize) -> *mut c_void;
    #[link_name = "_ZN6pectin7bootdev17recorded_gpt_uuidEv"]
    fn recorded_gpt_uuid() -> *const [u8; 16];
    #[link_name = "_ZN6pectin7bootdev22publish_sd_before_rootEbb"]
    fn publish_sd_before_root(apfs: bool, root: bool) -> bool;
}

pub(super) fn init() {
    // SAFETY: One invocation per process, after installing the FDT mapping.
    // The native driver finishes populating all nodes before returning.
    let ports = unsafe {
        initialize();
        &*ports()
    };
    let mut next = ports.targets;
    // SAFETY: The driver owns the complete immutable list, including copies
    // of the names that must survive the release of the firmware buffer.
    while let Some(target) = unsafe { next.as_ref() } {
        next = target.next;
        if target.compatible[0] == 0 {
            continue;
        }
        let bus = if target.spi { "spi" } else { "i2c" };
        let address = target.address;
        let clock = if target.spi {
            ports.spi[address as usize]
        } else {
            ports.i2c
        };
        if clock == 0 {
            continue;
        }
        let name = CStr::from_bytes_until_nul(&target.compatible).unwrap();
        std::println!(
            "target {bus} {address} {} hz={} mode={}",
            name.to_string_lossy(),
            target.hz,
            target.mode
        );
    }
    // SAFETY: Read the initialized boot state on the same thread. All
    // output buffers are local, disjoint and sized as declared by the driver.
    unsafe {
        std::println!("[harness] recorded={}", u8::from(has_recorded_root()));
        let mut charge = 0;
        if rtc_charge_microvolts(&mut charge) {
            std::println!("[harness] rtc charge {charge} uV");
        }
        for port in 0..2 {
            let mut request = 0;
            if !hdmi_audio_route(port, 10, &mut request).is_null() {
                std::println!("[harness] HDMI{port} audio DREQ {}", request & 31);
            }
        }
        let mut label = [0; 80];
        if !copy_root_media_matching(label.as_mut_ptr(), label.len()).is_null() {
            let label = CStr::from_ptr(label.as_ptr());
            std::println!(
                "[harness] keystore matching label {}",
                label.to_string_lossy()
            );
        }
    }
}

pub(super) fn recorded() -> Option<[u8; 16]> {
    // SAFETY: The initialized driver provides either null or its immutable GUID.
    unsafe { recorded_gpt_uuid().as_ref().copied() }
}

pub(super) fn early(disk: Partitions) -> bool {
    // SAFETY: Both inputs are by value and initialization has completed.
    unsafe { publish_sd_before_root(disk.has_apfs, disk.has_root) }
}
