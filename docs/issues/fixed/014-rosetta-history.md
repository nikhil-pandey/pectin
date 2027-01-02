# P014 · Rosetta read before a short instruction history

[Tracker](../README.md) / [Fixed](README.md) · Memory · Rust port · Landed in `815aa3d`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Pending |

At `735551f`, UBSan caught `hook.c` reading four bytes before the buffer
in `can_borrow` when the only preceding instruction was `0x6e040fe0` or `0x2efe1fe0` before `0x1e212800`.
The Rust hook checks for the preceding pair before borrowing temporary registers. A short history takes the
existing single-mark path for EL1 emulation.

## Pending verification

Repeat the one-instruction cases and check the single-mark fallback. On the Pi verify hook placement in both
translators and exercise Intel applications, including the EL1 emulation path.

## Code and checks

- [`hook.c`](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tools/rosetta/hook.c)
- [`lib.rs`](../../../crates/rosetta-hook/src/lib.rs)
- [`rosetta_hook.c`](https://github.com/nikhil-pandey/pectin/blob/dd6f8218efd7a96cad252b75552366fa120bdfb4/tests/cpu/rosetta_hook.c)
