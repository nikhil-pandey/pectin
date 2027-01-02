# P093 · Read scanout pixels from aligned byte storage

[Tracker](../README.md) / [Fixed](README.md) · Display · Host fixture · Seen at `34a6d31`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

The [scanout fixture](https://github.com/nikhil-pandey/pectin/blob/48ec83430658cc6ec91aa42a1fb15513ebb2dd0d/tests/drivers/scanout_host_test.cpp) gave
[`Canvas::clear`](../../../drivers/display/scanout.hpp) an aligned array of 32-bit integers. The clear writes
64-bit pairs on aligned rows. These stores through an incompatible integer type let the optimizer assume
the 32-bit elements had kept their initial values. GCC 13.2 at `-O2` emitted all four pair stores followed
by an unconditional assertion failure at line 788. It had eliminated the pixel reads.

Both fixture canvases now use aligned byte storage. The fixture copies each pixel into a 32-bit value with
`std::memcpy` and supplies aligned source bytes for the paired opaque copy. The driver, optimization flags
and expected pixels are unchanged. In each eight-pixel row the clear must write `0xcc332211` four times
and leave the fifth pixel and all three padding words at zero.

## Verification

On December 29, 2026, on ARM64 Azure Linux 3.0, the corrected fixture based on `34a6d31` produced identical
output under GCC 13.2 and Clang 18.1 at `-O0`, `-O2` and `-O3`. GCC's optimized output retained the loop
checking all 16 words. Changing one input bit in a temporary copy still failed the clear assertion at `-O2`.

Both [scanout targets](../../../tests/drivers/BUILD.bazel) passed in the default, release and native sanitizer
profiles. This verifies the host comparison. Live display checks remain in the
[final Pi pass](../../rust-migration.md#final-pi-verification).

```sh
bazelisk test --config=ci --config=release --nocache_test_results \
    //tests/drivers:scanout_host_cpp //tests/drivers:scanout_host_rust
```
