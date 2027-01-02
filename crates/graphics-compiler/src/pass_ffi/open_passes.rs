//! Pool exhaustion, reuse and recovery from tests/graphics/test_open_passes.c
//! at 19b4ae67. Always enter the real begin/end paths, including locks.
use crate::pass::creation::Descriptor;
use crate::resources;
use core::ffi::{CStr, c_int, c_void};
use core::ptr::{self, NonNull};
use pectin_graphics_v3d::compiler::OfflineDevice;

type Pools = [*mut c_void; 16];
type Message = [u8; 256];

struct OpenPass(NonNull<c_void>);

struct Fixture {
    pools: NonNull<Pools>,
    desc: Descriptor,
    error: Message,
}

impl Fixture {
    fn diagnostic(&self) -> &CStr {
        CStr::from_bytes_until_nul(&self.error).expect("unterminated render diagnostic")
    }

    fn allocated(&self) -> usize {
        // SAFETY: The native array is process-global. No call that can
        // allocate or release a pool overlaps this read of the table.
        unsafe { self.pools.as_ref() }
            .iter()
            .filter(|p| !p.is_null())
            .count()
    }

    fn begin(&mut self) -> Option<OpenPass> {
        // SAFETY: The descriptor borrows the live color allocation. The
        // disjoint diagnostic storage is exclusive through this call.
        NonNull::new(unsafe {
            super::start::begin_pass(&self.desc, self.error.as_mut_ptr(), self.error.len())
        })
        .map(OpenPass)
    }

    fn open(&mut self) -> OpenPass {
        self.begin()
            .unwrap_or_else(|| panic!("begin pass: {:?}", self.diagnostic()))
    }

    fn end(&mut self, pass: OpenPass) {
        // SAFETY: Each successful begin transfers one handle. The private
        // loop below consumes those handles once in order on the same device.
        let result =
            unsafe { super::finish::end_pass(pass.0.as_ptr(), ptr::null_mut(), &mut self.error) };
        assert!(result, "end pass: {:?}", self.diagnostic());
    }

    fn run(&mut self) {
        for _ in 0..8 {
            let pass = self.open();
            self.end(pass);
        }
        assert_eq!(self.allocated(), 1);
        let passes: [_; 16] = core::array::from_fn(|_| self.open());
        assert!(self.begin().is_none(), "accepted a seventeenth render pass");
        let message = self.diagnostic();
        let expected = b"too many render passes";
        assert!(
            message
                .to_bytes()
                .windows(expected.len())
                .any(|w| w == expected),
            "{message:?}"
        );
        for pass in passes {
            self.end(pass);
        }
        let last = self.open();
        self.end(last);
        assert_eq!(self.allocated(), 16);
        assert_eq!(resources::in_flight_limit(false), 4 - 1);
    }
}

// SAFETY: Sole entry in the standalone pass comparison executable.
#[unsafe(export_name = "main")]
extern "C" fn run() -> c_int {
    let state = crate::compiler_ffi::startup::state();
    // SAFETY: The fixture exclusively owns this compiler device.
    let device = unsafe { OfflineDevice::open(state.device) }.expect("offline device");
    // SAFETY: Publish readiness on the sole fixture thread after device setup.
    unsafe { *state.ready = true };
    assert!(
        !super::pending::window_server(),
        "expected application pools"
    );
    // SAFETY: No other thread can check out or retire a pool in this
    // fixture. Its count snapshots never overlap begin or end calls.
    let pools = NonNull::new(unsafe { crate::shadow_ffi::storage::Cache::locked().pools() })
        .expect("expected application pools");
    let color = device
        .buffer(64 * 1024, c"color")
        .expect("color allocation");
    let (handle, offset) = color.binding();
    Fixture {
        pools,
        desc: Descriptor::color_fixture(handle, offset, 80, 16, 64, 1),
        error: [0; 256],
    }
    .run();
    drop(color);
    drop(device);
    println!("PASS many passes open at once");
    0
}
