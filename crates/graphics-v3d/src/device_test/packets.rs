//! V3D 7.1 input records from Mesa 26.3.2 src/broadcom/cle/v3d_packet.xml.
//! Copyright © 2014–2017 Broadcom, © 2019–2021 Raspberry Pi Ltd.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.

#![allow(unsafe_code, reason = "Mesa's generated inline packet packers")]
#![allow(
    dead_code,
    reason = "the filtered header also contains tile-list and draw records"
)]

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
                // SAFETY: job_packets.c checks every field offset and packet
                // length against the same generated Mesa header.
                unsafe extern "C" {
                    #[link_name = concat!("pectin_mesa_", stringify!($native))]
                    fn pack(out: &mut [u8; $len], input: &$name);
                }
                let mut out = [0; $len];
                // SAFETY: The destination is exclusive, disjoint from the
                // input and exactly the size of the native packed record.
                unsafe { pack(&mut out, self) };
                out
            }
        }
    };
}

include!("mesa_packets.rs");
