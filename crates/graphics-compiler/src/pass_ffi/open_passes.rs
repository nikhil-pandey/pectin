//! Pool exhaustion, reuse and recovery from tests/graphics/test_open_passes.c
//! at 19b4ae67. Always enter the real native begin/end paths, including locks.
use crate::pass::creation::Descriptor;
use crate::resources;
use core::ffi::{CStr, c_int, c_void};
use core::ptr::{self, NonNull};
use pectin_graphics_v3d::compiler::OfflineDevice;

type Pools = [*mut c_void; 16];
type Message = [u8; 256];

struct OpenPass(NonNull<c_void>);

// SAFETY: compiler_abi.c supplies its private globals and the public Metal
// calls from mfcs.h. Only the main thread of this fixture accesses them.
unsafe extern "C" {
    fn pectin_fixture_device() -> *mut c_void;
    fn pectin_open_pass_pools() -> *const Pools;
    fn mfrp_pass_begin(desc: &Descriptor, error: &mut Message, capacity: usize) -> *mut c_void;
    fn mfrp_pass_end(
        pass: *mut c_void,
        gpu_us: *mut u64,
        error: &mut Message,
        capacity: usize,
    ) -> c_int;
}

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
        NonNull::new(unsafe { mfrp_pass_begin(&self.desc, &mut self.error, 256) }).map(OpenPass)
    }

    fn open(&mut self) -> OpenPass {
        self.begin()
            .unwrap_or_else(|| panic!("begin pass: {:?}", self.diagnostic()))
    }

    fn end(&mut self, pass: OpenPass) {
        // SAFETY: Each successful begin transfers one handle. The private
        // loop below consumes those handles once in order on the same device.
        let result =
            unsafe { mfrp_pass_end(pass.0.as_ptr(), ptr::null_mut(), &mut self.error, 256) };
        assert_ne!(result, 0, "end pass: {:?}", self.diagnostic());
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
    // SAFETY: The private storage has no prior users. All native calls finish
    // before the color buffer and then the offline device drop at exit.
    let device = unsafe { OfflineDevice::open(pectin_fixture_device()) }.expect("offline device");
    // SAFETY: Publish readiness after initialization. The result is either
    // the stable pool array or null for WindowServer, which this test rejects.
    let pools = NonNull::new(unsafe { pectin_open_pass_pools() }.cast_mut())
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
