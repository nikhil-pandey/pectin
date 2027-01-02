# P019 · Render upload rounding could reserve too little space

[Tracker](../README.md) / [Fixed](README.md) · Memory · Native correction · Landed in `bf25001`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Calculated | Host only |

At `23629e6`, the 256-byte upload alignment, 4 KiB backend rounding and
cursor addition used 32-bit arithmetic. A bounded arithmetic check showed that a rounded reservation
could be smaller than the requested copy. Reject requests whose page-rounded size cannot be represented
and compare the cursor end in a wider type. The check did not allocate or copy oversized buffers.

## How to verify

Check the last representable page, the first unrepresentable page and a nearly full cursor. Verify the
reservation covers the copy or fails before allocation.

## Code and checks

- [`resources.rs`](../../../crates/graphics-compiler/src/resources.rs)
- [Upload bounds](../../../crates/graphics-compositor/src/compositor/tests.rs)
- [`mfcs.c`](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/compiler/mfcs.c)
