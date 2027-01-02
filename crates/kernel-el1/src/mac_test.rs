//! Apple Silicon workloads from tests/cpu/{arithmetic,x86_float,complex_float}.c at 91a5bd73.

#![deny(
    unsafe_code,
    unsafe_op_in_unsafe_fn,
    clippy::undocumented_unsafe_blocks
)]

#[allow(dead_code, reason = "extend_load belongs to the scalar load tests")]
mod arithmetic;
mod complex;
mod float;

#[path = "mac_test/complex_float.rs"]
mod complex_float;
#[path = "mac_test/arithmetic.rs"]
mod flags;
#[path = "mac_test/native.rs"]
mod native;
#[path = "mac_test/x86_float.rs"]
mod x86_float;

// Each original executable started with its own copy of the same xorshift state.
// Keep the conditional draws in each distribution in their original order.
struct Random(u64);

impl Random {
    fn new() -> Self {
        Self(0x2545_f491_4f6c_dd1d)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn half(&mut self, wide: bool, number: fn(&mut Self, u32, u32) -> u64) -> u64 {
        if wide {
            number(self, 52, 11)
        } else {
            number(self, 23, 8) | (number(self, 23, 8) << 32)
        }
    }
}
