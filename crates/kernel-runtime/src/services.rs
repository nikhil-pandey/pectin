//! Boot-owned service records and Darwin interfaces for macOS 26B131.
#![allow(
    unsafe_code,
    reason = "Native providers, startup lifetimes and XNU calls"
)]

use core::ffi::{CStr, c_char, c_void};
use pectin_driver_gpio::Console;

use pectin_driver_power::{LedHardware, LedStartup};
use pectin_driver_storage::startup::{activity_led, charge, cooling, ports};
pub(super) use pectin_driver_storage::startup::{
    initialize as boot, publish_boot_uuid as uuid, root_resolved as resolved,
};
use pectin_platform_mailbox::channel;
use pectin_platform_mailbox_channel::{Mailbox, Reply, readings};

pub(super) use pectin_kernel_iokit::log_words as log;

// SAFETY: These are the freestanding Itanium symbols and primitive or
// borrowed arguments called by kernel/runtime/root_search.cpp at 164adca9.
// All providers are built without exceptions and keep boot-owned data live.
unsafe extern "C" {
    #[link_name = "_ZN6pectin3eth16prepare_boot_macEv"]
    pub(super) fn mac();
    #[link_name = "_ZN6pectin3aes16register_serviceEv"]
    pub(super) fn aes() -> bool;
    #[link_name = "_ZN6pectin5sdhci16register_serviceEv"]
    pub(super) fn sd() -> bool;
    #[link_name = "_ZN6pectin4nvme13register_nvmeEv"]
    pub(super) fn nvme() -> bool;
    #[link_name = "_ZN6pectin3v3d4initEv"]
    pub(super) fn gpu() -> bool;
    #[link_name = "_ZN6pectin7v3d_svc16register_serviceEv"]
    pub(super) fn accelerator() -> bool;
    #[link_name = "_ZN6pectin7display16register_displayEv"]
    pub(super) fn display() -> bool;
    #[link_name = "_ZN6pectin3eth17register_ethernetEv"]
    pub(super) fn ethernet() -> bool;
    #[link_name = "_ZN6pectin8platform11kStorageOpsE"]
    static WIFI_STORAGE: pectin_kernel_iokit::Operations;
    #[link_name = "_ZN6pectin5sdhci20root_device_resolvedEv"]
    pub(super) fn release();
    #[link_name = "_ZN6pectin10hdmi_audio15register_deviceEv"]
    pub(super) fn audio();
    #[link_name = "_ZN6pectin3cam4initEv"]
    pub(super) fn camera() -> bool;
    #[link_name = "_ZN6pectin3led8hardwareE"]
    static mut HARDWARE: LedHardware;
    #[link_name = "_ZN6pectin3eth15get_mac_addressEPh"]
    fn address(output: *mut u8) -> bool;
    static pectin_ethernet_hooks: EthernetHooks;

    #[link_name = "kpi_PE_parse_boot_argn"]
    pub(super) fn parse(key: *const c_char, value: *mut c_void, size: i32) -> i32;
    #[link_name = "kpi_IOFindBSDRoot"]
    pub(super) fn lookup(
        name: *mut c_char,
        capacity: u32,
        device: *mut u32,
        flags: *mut u32,
    ) -> i32;
    #[link_name = "kpi_OSKextLoadKextWithIdentifier"]
    pub(super) fn load(id: *const c_char) -> i32;
    #[link_name = "kpi_IOMallocData"]
    pub(super) fn allocate(size: usize) -> *mut c_void;

    // The linker emits one aligned word in .data and each verified
    // method list in .rodata from the release-specific binding profile.
    static mut pectin_kept_sites: *mut u64;
    static pectin_startup_pci: [u32; 6];
    static pectin_startup_clock: [u32; 3];
    static pectin_startup_hid: [u32; 9];
    static pectin_startup_smc: [u32; 8];
    static pectin_startup_apple_smc: [u32; 1];
    static pectin_startup_rtc: [u32; 9];
    static pectin_startup_ean: [u32; 5];
    static pectin_startup_nvram: [u32; 7];
    static pectin_startup_serial: [u32; 16];
    static pectin_startup_header: [u32; 4];
    static pectin_startup_user_client: [u32; 6];
}

// SAFETY: Native audio and display retain this opaque address for the
// boot. All users share the same transmitter and nonblocking lock.
#[unsafe(export_name = "pectin_uart_console")]
static CONSOLE: Console = Console::unmapped();

// SAFETY: The IOAudioFamily startup diagnostic has no arguments.
#[unsafe(no_mangle)]
extern "C" fn pectin_uart_ready() -> bool {
    CONSOLE.ready()
}

// SAFETY: uart_log.hpp lends a terminated format and matching Darwin
// argument words, including the pointees of all non-null string arguments.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_uart_log(format: *const c_char, words: *const u64, count: usize) {
    // SAFETY: The template keeps the initialized array and strings alive
    // until this call returns. Only the zero-argument form passes null.
    unsafe {
        let words = if count == 0 {
            &[]
        } else {
            core::slice::from_raw_parts(words, count)
        };
        CONSOLE.log_words(CStr::from_ptr(format), words);
    }
}

pub(super) unsafe fn prepare() {
    // SAFETY: Bootstrap runs the sole probe before service publication.
    unsafe { pectin_driver_gpio::prepare_console(&CONSOLE) };
}

pub(super) unsafe fn pins() {
    // SAFETY: Boot discovery retains the immutable plan and target list.
    // Initialize the header only after the UART probe and RP1 startup.
    // The linker checked the three release-specific method lists.
    unsafe {
        if let Some(mut header) = pectin_driver_gpio::setup(ports(), &CONSOLE) {
            // Borrow the UART window in place. A freestanding memcpy
            // of the full record would use XNU's reserved x18.
            if let Some(serial) = header.serial().as_mut() {
                pectin_driver_serial::publish(serial, &pectin_startup_serial);
            }
            header.publish(&pectin_startup_header, &pectin_startup_user_client);
        }
    }
}

#[repr(C)]
struct EthernetHooks {
    slots: [u32; 12],
    join: unsafe extern "C" fn(*mut c_void) -> bool,
    shutdown: unsafe extern "C" fn(*mut c_void, u32),
    ifnet: unsafe extern "C" fn(*const c_void) -> *mut c_void,
}

const _: () = {
    assert!(size_of::<EthernetHooks>() == 72);
    assert!(core::mem::offset_of!(EthernetHooks, join) == 48);
    assert!(core::mem::offset_of!(EthernetHooks, shutdown) == 56);
    assert!(core::mem::offset_of!(EthernetHooks, ifnet) == 64);
};

pub(super) unsafe fn publish_sites(sites: *mut u64) {
    // SAFETY: The linker places this writable, aligned word at the start
    // of driver data. Preserve the single ARM64 release store consumed
    // across the EL1 boundary after the entire table is initialized.
    unsafe {
        core::arch::asm!(
            "stlr {value}, [{slot}]",
            value = in(reg) sites,
            slot = in(reg) &raw mut pectin_kept_sites,
            options(nostack, preserves_flags),
        );
    }
}

pub(super) unsafe fn rp1() {
    // SAFETY: Discovery runs once with the linker-checked IOService slots.
    unsafe { pectin_platform_rp1::initialize(&pectin_startup_pci) }
}

pub(super) unsafe fn sync() -> bool {
    // SAFETY: The native driver supplies permanent callbacks and validates
    // the slot list before linking. The MAC worker has not started yet.
    unsafe {
        let hooks = &pectin_ethernet_hooks;
        pectin_driver_ethernet::register_timesync(
            pectin_platform_rp1::provider(),
            &hooks.slots,
            address,
            hooks.join,
            hooks.shutdown,
            hooks.ifnet,
        )
    }
}

unsafe fn acquire_keys() -> *const pectin_kernel_keystore::BoardKeys {
    let channel = channel();
    // SAFETY: Only serialized discovery initializes the revision slot.
    // Later callers observe the permanent cache without filling it again.
    unsafe { pectin_kernel_keystore::init(channel, channel.revision_slot(), address, log) }
}

pub(super) unsafe fn keys() {
    // SAFETY: This is the initial, serialized acquisition before publication.
    unsafe { acquire_keys() };
}

// SAFETY: Native AES registration and its readers run after keys(). They
// borrow the same immutable boot record declared in native/identity.hpp.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_keystore_init() -> *const pectin_kernel_keystore::BoardKeys {
    // SAFETY: Discovery completed the initial acquisition before AES startup.
    unsafe { acquire_keys() }
}

pub(super) use pectin_kernel_keystore::verify_root as verify;

pub(super) unsafe fn store() {
    // SAFETY: keys() already published the permanent cache. The generated
    // table contains the five checked IOService slots for this release.
    unsafe {
        pectin_kernel_keystore::initialize_store(&pectin_startup_ean);
    }
}

pub(super) unsafe fn mailbox() -> bool {
    // SAFETY: The sole discovery path owns the channel and its boot
    // settings. The linker verifies the IOService size and report slots.
    unsafe { pectin_driver_power::start_clocks(&pectin_startup_clock) }
}

pub(super) unsafe fn smc() -> bool {
    // SAFETY: Discovery supplies the checked class and user-client indices
    // from this release. Both thermal sensors use the button's HID layout.
    unsafe {
        pectin_driver_sensors::start_smc(
            &pectin_startup_smc,
            &pectin_startup_user_client,
            pectin_startup_apple_smc[0],
            &pectin_startup_hid,
        )
    }
}

pub(super) unsafe fn button() -> bool {
    // SAFETY: The startup thread owns registration. The linker supplies
    // the five verified HID overrides and four common table fields.
    unsafe { pectin_driver_power::start_button(channel(), &pectin_startup_hid) }
}

pub(super) unsafe fn board() {
    // SAFETY: Serialized discovery has prepared the permanent mailbox.
    // Publication checks readiness before reading or modifying the registry.
    unsafe { pectin_platform_bcm2712::publish(channel()) }
}

pub(super) unsafe fn led() {
    // SAFETY: The firmware record and bank live throughout boot. No SD
    // operation has accessed the activity record yet. Logging borrows
    // only static formats and the one indicated unsigned GPIO number.
    unsafe {
        let config = activity_led();
        let result =
            pectin_driver_power::start_led(config, &raw mut HARDWARE, 0x10_7d51_7c00, 16_384 - 1);
        if matches!(result, LedStartup::Input) {
            log(
                c"[pectin:led] ACT pin %u is not an output, leaving it alone\n",
                &[config.pin.into()],
            );
        }
        if matches!(result, LedStartup::Unsupported) {
            log(
                c"[pectin:led] ACT trigger not supported, keeping its default state\n",
                &[],
            );
        }
        if matches!(result, LedStartup::Failed | LedStartup::Input) {
            log(c"[pectin:led] ACT LED left as the firmware set it\n", &[]);
        }
    }
}

pub(super) unsafe fn rtc() -> bool {
    // SAFETY: The board channel is permanent. The optional charge is
    // consumed synchronously and the linker checks the IORTC slots.
    unsafe {
        let channel = channel();
        let channel = channel.ready().then_some(channel);
        let setting = channel.and_then(|_| charge());
        pectin_driver_rtc::register(channel, setting, &pectin_startup_rtc)
    }
}

pub(super) unsafe fn nvram() -> bool {
    // SAFETY: The linker validates all six indices before controller startup.
    unsafe {
        let [count, d0, d1, meta, sync, read, write] = pectin_startup_nvram;
        pectin_driver_nvram::register(count, d0, d1, meta, sync, read, write)
    }
}

pub(super) unsafe fn fan() -> bool {
    // SAFETY: Boot device, mailbox and RP1 initialization are complete.
    // The cooling configuration and both mappings are permanent.
    unsafe {
        pectin_driver_sensors::start_fan(
            cooling(),
            channel(),
            pectin_driver_power::avs_mapping(),
            pectin_platform_rp1::base(),
        )
    }
}

pub(super) unsafe fn wifi() {
    let mut enabled = 1i32;
    // SAFETY: The parser can write at most the size of this local integer.
    unsafe {
        parse(
            c"pi5_wifi".as_ptr(),
            (&raw mut enabled).cast(),
            size_of::<i32>() as i32,
        )
    };
    if enabled == 0 {
        return;
    }

    let channel = channel();
    let ready = channel.ready();
    let revision = channel.revision();
    // query_telemetry sampled all six properties before checking the model.
    readings(
        |words| matches!(channel.exchange(words), Reply::Received),
        ready,
    );
    // SAFETY: This is the sole startup probe. Both native station profiles
    // supply the same permanent DMA operations for the boot reservation.
    unsafe {
        pectin_driver_wifi::probe(
            revision,
            pectin_platform_bcm2712::is_d0(revision),
            &WIFI_STORAGE,
        )
    }
}

pub(super) unsafe fn bluetooth() -> bool {
    // SAFETY: WLAN probing finished. The shared channel and MAC getter
    // are permanent and the linker validates the selected UART slots.
    unsafe { pectin_driver_bluetooth::register(channel(), address, &pectin_startup_serial) }
}
