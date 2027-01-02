# P111 · Link the renderer fixtures against the required operations

[Tracker](../README.md) / [Fixed](README.md) · Build · Seen at `cb2c523` · Fixed in `7352d68`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

After the compiler and compositor began sharing one Rust V3D backend, the Linux ARM64 release build
passed. The default and native sanitizer builds failed to link seven standalone compiler fixtures. The
linker pulled unused Mesa, IOKit and compositor operations from the same unoptimized objects as the
fixture code. The [mip cache fixture](https://github.com/nikhil-pandey/pectin/blob/4f584496719239d68bc6c4fa3ec7067112b216d2/tests/graphics/test_mip_cache.c) also needed
`mf_miptree_layout`, which the combined comparison archive did not define.

The [fixture link settings](../../../tests/graphics/BUILD.bazel) discard unused sections on Linux and
macOS. The [compiler comparison](../../../crates/graphics-compiler/BUILD.bazel) includes the mip operation.
The [GPU reference](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/tools/graphics/gpu_test/gpu_test.c) separately needs
`mf_tfu_raster_to_uif` and now uses the prepared V3D comparison archive in
[the graphics build checks](../../../tests/graphics.sh). Neither operation is required in the production
renderer.

Rebuilding all three Bazel profiles and linking the mip and GPU binaries succeeded on Linux ARM64.
The fixture assertions and end-to-end Mac build remain separate checks.
