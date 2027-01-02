//! V3D 7.1 input records from Mesa 26.3.2 src/broadcom/cle/v3d_packet.xml.
//! Copyright © 2014–2017 Broadcom, © 2019–2021 Raspberry Pi Ltd.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.

#![allow(unsafe_code, reason = "Mesa's generated inline packet packers")]
#![allow(
    dead_code,
    reason = "Mesa also emits the unused no-guardband clipper variant"
)]

// The original fixture restricted the generated fixed-point fields more
// narrowly than Mesa. Verify those restrictions before packing each record.
macro_rules! check_fixed_point {
    (SAMPLER_STATE, $input:expr) => {
        for level in [$input.min_level_of_detail, $input.max_level_of_detail] {
            let scaled = level * 256.0;
            assert!((0.0..=4095.0).contains(&scaled));
            assert_eq!(scaled, (scaled as u32) as f32);
        }
        assert_eq!($input.fixed_bias, 0.0);
    };
    (VIEWPORT_OFFSET, $input:expr) => {
        for fine in [$input.fine_x, $input.fine_y] {
            assert!((0.0..=4194303.0).contains(&(fine * 256.0)));
        }
    };
    ($packet:ident, $input:expr) => {};
}

macro_rules! packet {
    ($name:ident, $native:ident, $len:literal, $size:literal, $align:literal;
      $($field:ident: $ty:ty = $default:expr, $offset:literal;)+) => {
        #[repr(C)]
        pub(crate) struct $name {
            $(pub $field: $ty,)+
        }

        const _: () = {
            use core::mem::{align_of, offset_of, size_of};
            assert!(size_of::<$name>() == $size && align_of::<$name>() == $align);
            $(assert!(offset_of!($name, $field) == $offset);)+
        };

        impl Default for $name {
            fn default() -> Self {
                Self { $($field: $default,)+ }
            }
        }

        impl $name {
            pub(crate) fn pack(&self) -> [u8; $len] {
                check_fixed_point!($native, self);
                // SAFETY: job_packets.h checks every field offset and packet
                // length against the same generated Mesa header.
                unsafe extern "C" {
                    #[link_name = concat!("pectin_mesa_", stringify!($native))]
                    safe static PACK: unsafe extern "C" fn(
                        *mut core::ffi::c_void, &mut [u8; $len], &$name,
                    );
                }
                let mut out = [0; $len];
                // SAFETY: The destination is exclusive, disjoint from the
                // input and exactly the size of the native packed record.
                // Addresses are resolved and the build disables relocations,
                // so the generated packer never dereferences user data.
                unsafe { PACK(core::ptr::null_mut(), &mut out, self) };
                out
            }
        }
    };
}

include!("mesa_packets.rs");
