//! C exports for media/hevc/src/pace.h.
#![allow(unsafe_code, reason = "Preserve the three native pacing entry points")]

use core::ffi::c_uint;
use pectin_hevc_bitstream::Pace;

// Keep the exported names explicit. All three methods share one borrowing contract.
macro_rules! export_pace {
    ($($symbol:ident => $method:ident($($arg:ident: $ty:ty),*) $(-> $result:ty)?;)+) => {
        $(
            /// # Safety
            /// The caller must supply an aligned, non-null, zero-initialized or previously
            /// updated pacing state and grant exclusive access for the duration of the call.
            // SAFETY: Each symbol matches pace.h. The native engine allocates with calloc
            // and holds its lock across calls. The C reference is linked separately or renamed.
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn $symbol(state: &mut Pace, $($arg: $ty),*) $(-> $result)? {
                state.$method($($arg),*)
            }
        )+
    };
}

export_pace! {
    pace_seen => seen(at: i64, level: c_uint);
    pace_took => took(us: u32);
    pace_wants => wants(level: c_uint, key: bool, joins: bool, in_time: bool) -> bool;
}
