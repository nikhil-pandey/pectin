# P094 · Keep HDMI divider checks constant under GCC sanitizers

[Tracker](../README.md) / [Fixed](README.md) · Audio · Host fixture · Seen at `2aa1434` · Fixed in `9a49003`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

GCC 13.2 rejected the [HDMI slot fixture](../../../tests/drivers/hdmi_audio_slot_test.cpp) while evaluating
its seven sample rates at compile time. With `-fsanitize=undefined`, checking the address of an element of
[`kPcmRates`](../../../drivers/audio/hdmi_audio_format.hpp) against null was no longer a constant expression.
The first failure was the 32,000 Hz lookup. Both the C++ reference and Rust driver targets failed to build.

The fixture now binds a reference to the selected rate and compares its MAI divider. A missing rate fails
constant evaluation at the dereference. All seven lookup inputs, expected dividers and driver code are unchanged.

The [two exhaustive slot workloads](../../../tests/drivers/BUILD.bazel) also need more time than the other audio
tests. The unoptimized C++ and Rust runs took 63.2 and 56.1 seconds at `2aa1434`. With native sanitizers the Rust
test finished in 131.1 seconds and the C++ reference reached a 300-second timeout. The slot tests now use Bazel's
long timeout for C++ and moderate timeout for Rust.

## Verification

On December 29, 2026, on ARM64 Azure Linux 3.0.20261207, GCC 13.2 reproduced the failure with UBSan alone.
AddressSanitizer alone accepted the original assertion. Both targets compiled with both sanitizers after the fix.
Two temporary changes independently caused the corrected assertion to fail. A zero rate mask triggered a null
dereference during constant evaluation, and changing the expected 32,000 Hz divider by one bit failed the comparison.

Both release targets passed at `9a49003`. This host fixture simulates register access. Live HDMI audio checks
remain in the [final Pi pass](../../rust-migration.md#final-pi-verification).

```sh
bazelisk test --config=ci --config=sanitize --nocache_test_results \
    //tests/drivers:audio_slot_cpp //tests/drivers:audio_slot_rust
```
