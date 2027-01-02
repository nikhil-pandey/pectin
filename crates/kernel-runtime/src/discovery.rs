//! Serialized BSD root discovery from kernel/runtime/root_search.cpp at 164adca9.
#![allow(
    unsafe_code,
    reason = "Borrowed BSD outputs, XNU allocation and startup-only service calls"
)]

use core::ffi::c_char;
use core::sync::atomic::AtomicBool;

use crate::vmm_identity::Identity;
use crate::{addon, services, startup};

pub(super) static IDENTITY: Identity = Identity::new();
static PENDING: AtomicBool = AtomicBool::new(true);
// FlagM sites left in place are indexed by physical address. The EL1
// handler analyzes each instruction once. Keep the mask in fast_path.S
// and the index in kernel-el1/src/kept_sites.rs in sync with this size.
// See ACKNOWLEDGMENTS.md and third_party/licenses/cam396.txt.
const KEPT_SITES: usize = 16_384;

// Startup is serial. Consume discovery before calling out, even on a
// non-board boot or a failed first lookup.
fn begin() -> bool {
    if !startup::take_discovery(&PENDING) {
        return false;
    }
    let mut enabled = 0_i32;
    // SAFETY: The boot option is terminated. XNU receives exactly one
    // initialized signed word to fill for the duration of the query.
    let present = unsafe {
        services::parse(
            c"pectin_pi5".as_ptr(),
            (&raw mut enabled).cast(),
            size_of::<i32>() as i32,
        )
    };
    startup::board_enabled(present != 0, enabled)
}

fn publish_table() {
    // SAFETY: A successful allocation is fresh, aligned and permanent.
    // Zero each word before publishing the pointer to the EL1 shim.
    unsafe {
        let sites = services::allocate(KEPT_SITES * size_of::<u64>()).cast::<u64>();
        if !sites.is_null() {
            for index in 0..KEPT_SITES {
                sites.add(index).write_volatile(0);
            }
            services::publish_sites(sites);
        }
    }
}

// Matching may block. Put en0 in TimeSync's discovery window and satisfy
// the AES service wait before bringing up the rest of the board.
unsafe fn discover() {
    // SAFETY: Only the first, enabled BSD lookup enters here. Every service
    // below sees its original boot dependencies in order. Diagnostics use
    // static formats with the indicated Darwin argument words.
    unsafe {
        // XNU charges allocations to the loaded kext containing the caller.
        let error = services::load(c"com.apple.filesystems.acfs".as_ptr());
        if error != 0 {
            services::log(
                c"[pectin:platform] host kext did not load: %#x\n",
                &[error as u64],
            );
        }
        services::boot();
        services::prepare();
        services::rp1();
        services::mac();
        if !services::sync() {
            services::log(
                c"[pectin:platform] en0 unavailable for early clock discovery\n",
                &[],
            );
        }
        services::keys();
        services::aes();
        publish_table();

        services::log(c"[pectin:platform] initializing board and storage\n", &[]);
        services::mailbox();
        services::board();
        services::store();
        // ACT and SD share a GPIO bank. Initialize the LED first.
        services::led();
        services::rtc();
        services::nvram();
        services::sd();
        services::nvme();
        addon::start();

        services::log(
            c"[pectin:platform] attaching display and peripherals\n",
            &[],
        );
        if services::gpu() {
            services::accelerator();
        }
        services::display();
        services::pins();
        services::ethernet();
        services::fan();
        // WLAN finishes probing before Bluetooth takes the shared GPIO words.
        services::wifi();
        IDENTITY.enable_bluetooth();
        services::bluetooth();
    }
}

/// # Safety
/// Serialize BSD startup. Lend the original IOFindBSDRoot outputs for the
/// whole lookup, including reporting any name returned on failure.
pub(super) unsafe fn find(
    name: *mut c_char,
    capacity: u32,
    device: *mut u32,
    flags: *mut u32,
) -> i32 {
    // SAFETY: The caller supplies the original kernel buffers. Only a
    // non-null name with nonzero capacity reaches the boot media services.
    unsafe {
        if begin() {
            discover();
        }
        let status = services::lookup(name, capacity, device, flags);
        let actions = startup::root_actions(!name.is_null(), capacity, status);
        if actions.report_media {
            let id = services::resolved(name);
            services::verify(id, name);
            if actions.publish_uuid {
                services::uuid(id);
            }
        }
        if actions.start_services {
            services::button();
            services::smc();
        }
        // Release deferred SD devices on every attempt, after disk numbering.
        services::release();
        if actions.start_services {
            services::audio();
            services::camera();
        }
        status
    }
}
