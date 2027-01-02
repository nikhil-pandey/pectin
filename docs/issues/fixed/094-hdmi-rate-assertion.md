# P094 · Keep HDMI divider checks constant under GCC sanitizers

[Tracker](../README.md) / [Fixed](README.md) · Audio · Host fixture · Seen at `2aa1434` · Fixed in `9a49003`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

GCC 13.2 rejected the [HDMI slot fixture](https://github.com/nikhil-pandey/pectin/blob/8d64de05b2184b63e153554768d0a9f736dae17c/tests/drivers/hdmi_audio_slot_test.cpp) while evaluating
its seven sample rates at compile time. With `-fsanitize=undefined`, checking the address of an element of
[`kPcmRates`](https://github.com/nikhil-pandey/pectin/blob/52d928b246d40f49f6d92a7e8b60c626a6ea7a7b/drivers/audio/hdmi_audio_format.hpp) against null was no longer a constant expression.
The first failure was the 32,000 Hz lookup. Both the C++ reference and Rust driver targets failed to build.

The fixture now binds a reference to the selected rate and compares its MAI divider. A missing rate fails
constant evaluation at the dereference. All seven lookup inputs, expected dividers and driver code are unchanged.

The [two exhaustive slot workloads](../../../tests/drivers/BUILD.bazel) also need more time than the other audio
tests. The unoptimized C++ and Rust runs took 63.2 and 56.1 seconds at `2aa1434`. With native sanitizers the Rust
test finished in 131.1 seconds and the C++ reference reached a 300-second timeout. At `41fabb1`, the C++ run
also exceeded 900 seconds. With GCC 13.2, both `-O1` and `-O2` took about 73 seconds for the PCM and surround
checks and another 67 seconds for just the first of 56 packet scenarios.

Bazel now divides the C++ reference across 14 shards in every profile. Each shard runs four complete
combinations of port, chip, initial packet state and sample rate. The first shard also runs the lock, PCM
and surround checks. A direct launch and the Rust target still run the whole workload in one process.

## Verification

On December 29, 2026, on ARM64 Azure Linux 3.0.20261207, GCC 13.2 reproduced the failure with UBSan alone.
AddressSanitizer alone accepted the original assertion. Both targets compiled with both sanitizers after the fix.
Two temporary changes independently caused the corrected assertion to fail. A zero rate mask triggered a null
dereference during constant evaluation, and changing the expected 32,000 Hz divider by one bit failed the comparison.

Both release targets passed at `9a49003`. After sharding, all ten audio checks passed with GCC ASan and UBSan.
The longest C++ shard took 345.6 seconds and Rust took 131.5 seconds. GCC default, release and sanitizer runs
and Clang 18.1.8 sanitizer runs each covered all 33,376 packet and timeout cases per implementation. A direct
release run matched that count. All 198 assertion lines and the packet scenario body are unchanged.

This host fixture simulates register access. Live HDMI audio checks
remain in the [final Pi pass](../../rust-migration.md#final-pi-verification).

```sh
bazelisk test --config=ci --config=sanitize --nocache_test_results \
    //tests/drivers:audio_slot_cpp //tests/drivers:audio_slot_rust
```
