# Acknowledgments

Special thanks to **Cam396** for showing how to adapt an Apple kernelcache for Raspberry Pi in [Project Malum](https://github.com/Cam396/ProjectMalum/tree/a927bb6c66b5605c71ae692988f9a9db268d65f0). Parts of pectin’s kernel translator, drivers and graphics stack build on that work, including the [USB bridge](docs/apple-usb.md#source-and-credit), fixed shader recipes, GPU programs, [Rosetta 2 support](docs/rosetta.md), the emulation of [complex-number](https://github.com/nikhil-pandey/pectin/blob/e89d05e4c6fa3cd94a494e9d6d3b27eb4a7ee206/kernel/translation/complex_float.h) and [unaligned atomic](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/unaligned.h) instructions and selected [HDMI settings and register write sequences](https://github.com/nikhil-pandey/pectin/blob/4f471a1f5e98ead59c5d0035261435e8eb3f17f2/drivers/display/hdmi_kms_bcm2712.cpp). [Cam396’s license notice](third_party/licenses/cam396.txt) describes the scope of the MIT license for that work.

[Storage descriptor dispatch](crates/kernel-iokit/src/segment.rs) preserves the mapper option and virtual
method lookup from `drivers/storage/request.hpp` at `0022adac`, credited to
[Cam396’s Project Malum](https://github.com/Cam396/ProjectMalum/commit/0b2264c)
under the [MIT license](third_party/licenses/cam396.txt).

The Rust ports retain that credit for the parts derived from Project Malum. Pectin's
[EL1 controller](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/controller.c) and [exception shim](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/el1_shim.c)
now live in [kernel-el1](crates/kernel-el1/src/), the [resident EL2 code](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/shim/el2.c) in
[kernel-el2](crates/kernel-el2/src/) and the [Rosetta instruction hook](https://github.com/nikhil-pandey/pectin/blob/dafd44e77a4f32e9f4eb5e983038793a9e5455db/tools/rosetta/hook.c) in
[rosetta-hook](crates/rosetta-hook/src/). These translations of the C sources at `735551f` retain the
assembly entry points, interrupt and firmware interfaces, and floating-point emulation marks.

The [Rust alignment handler](crates/kernel-el1/src/unaligned.rs) and [complex instruction dispatch](crates/kernel-el1/src/shim.rs)
adapt Pectin's [unaligned.c](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/unaligned.c) and [el1_shim.c](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/el1_shim.c) at
[`03ea77b`](https://github.com/Cosmo/pectin/commit/03ea77ba20b14832c48d4f58e1d1756a1b1821a8).
These ports retain Cam396's Project Malum credit, the shared vector arithmetic and the native assembly routines.
The [EL1 integer helpers](crates/kernel-el1/src/arithmetic.rs) retain this credit for the FlagM and rounding
operations translated from [flagm.h](https://github.com/nikhil-pandey/pectin/blob/533d37be0097a6d5ed54b1e0aeacf45a0de1abee/kernel/translation/flagm.h), [rounding.h](https://github.com/nikhil-pandey/pectin/blob/533d37be0097a6d5ed54b1e0aeacf45a0de1abee/kernel/translation/rounding.h)
and the translated flag behavior in [x86_float.h](https://github.com/nikhil-pandey/pectin/blob/533d37be0097a6d5ed54b1e0aeacf45a0de1abee/kernel/translation/x86_float.h) at `a97cc21`.
The [scalar](crates/kernel-el1/src/float.rs) and [complex](crates/kernel-el1/src/complex.rs) operand helpers
retain Cam396's credit for [x86_float.h](https://github.com/nikhil-pandey/pectin/blob/533d37be0097a6d5ed54b1e0aeacf45a0de1abee/kernel/translation/x86_float.h) and
[complex_float.h](https://github.com/nikhil-pandey/pectin/blob/e89d05e4c6fa3cd94a494e9d6d3b27eb4a7ee206/kernel/translation/complex_float.h) at `1c256e0`. Rust selects operands and processes flags.
The native assembly still performs floating-point arithmetic and preserves the live registers.
The [fast path register predictions](crates/kernel-el1/src/qemu/fast_path/reference.rs) independently translate
the FlagM, rounding and x86 floating-point operations from the same headers at `533d37be` and retain
Cam396’s Project Malum credit.
The [freestanding emulation workload](crates/kernel-el1/src/qemu/emulation.rs) and its independent
[complex instruction predictions](crates/kernel-el1/src/qemu/emulation/complex.rs) adapt `tests/cpu/emulation.c`
and `kernel/translation/complex_float.h` at `e89d05e4` with the same Project Malum credit.
The [Rust Cortex-A76 instruction rules](crates/kernel-a76/src/lib.rs) translate
[`a76.h`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/a76.h) at `9c4c52b` for the host converter and EL1 shim. They retain
Cam396's [Project Malum credit and license](third_party/licenses/cam396.txt).

The [Rust FlagM liveness search](crates/kernel-el1/src/flag_sites.rs) translates
[`flag_sites.h`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/flag_sites.h) at `15eaedfa` and retains Cam396’s Project Malum credit.
The [EL1 memory adapter](crates/kernel-el1/src/memory.rs) supplies the original sequence of instruction reads.

The [FlagM table index](crates/kernel-el1/src/kept_sites.rs) and
[scalar memory accesses](crates/kernel-el1/src/scalar.rs) translate
[`kept_sites.h`](https://github.com/nikhil-pandey/pectin/blob/533d37be0097a6d5ed54b1e0aeacf45a0de1abee/kernel/translation/kept_sites.h) and [`scalar.h`](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/kernel/translation/scalar.h) at `3d268fa`.
They retain the EL1 port’s Project Malum credit. The index uses the same shifts and mask as the
[assembly handler](kernel/translation/fast_path.S). Scalar transfers that cross a page boundary resolve
both sides before accessing memory.

The [Rust USB bridge](crates/driver-usb/src/bridge.rs) translates PCI address decoding and BAR routing from
[Pectin’s C++ bridge](https://github.com/nikhil-pandey/pectin/blob/d70ea55fd96680104d2bfbef311228091fd5493d/drivers/usb/apple_usb_bridge.hpp).
The address fields date to `0f46335` and configuration access to `fa7c578`. The initial PCI bytes and write
mask also moved from that header at `d70ea55f`. The Rust port retains Cam396’s
[Project Malum credit and license](docs/apple-usb.md#source-and-credit). The same credit applies to the
[Rust device tree builder](crates/tools-device-tree/src/usb.rs), which translates the PCI bridge properties
from [Pectin’s Python builder](platform/device-tree/usb_bridge.py) at `78de17a`. The [Stage 1 bridge](crates/platform-rp1/src/stage1.rs)
translates `kernel/shim/usb_bridge.cpp` at `1d1bf1e6` and retains the USB window layout and Cam396’s
[Project Malum attribution](docs/apple-usb.md#source-and-credit). The [Rust DMA range planner](crates/driver-usb/src/dma.rs)
translates segment clipping, page splitting and allocation rounding from [the USB adapter](https://github.com/nikhil-pandey/pectin/blob/0fdb947d10ba7e3ba42275db20cd4b72d81f9c59/drivers/usb/apple_usb_dma.cpp)
at `0fdb947d` under the same credit and license. The Rust DMA traversal and
[cache operations](crates/driver-usb/src/cache.rs) continue that adaptation from
[`96b915a6`](https://github.com/nikhil-pandey/pectin/blob/96b915a67d8af403fa5d9c61bbafd399ac787e1e/drivers/usb/apple_usb_dma.cpp)
with Cam396’s Project Malum credit and [MIT license](third_party/licenses/cam396.txt).

The [USB controller](crates/driver-usb/src/controller.rs), [cache module](crates/driver-usb/src/cache.rs)
and [ARM64 entries](crates/driver-usb/src/entries.rs) adapt Pectin’s
[controller](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/usb/apple_usb.cpp) and
[DMA hooks](https://github.com/nikhil-pandey/pectin/blob/a5fffc732262e515e17514cb8f219472dc5b8238/drivers/usb/apple_usb_dma.cpp)
at `a5fffc73` under the same [Cam396 credit and license](docs/apple-usb.md#source-and-credit).

The [fixed Metal shaders](crates/graphics-metal/src/recipes.rs) and [NIR builder](crates/graphics-metal/src/nir.rs)
translate the [C++ recipes](https://github.com/nikhil-pandey/pectin/blob/8b9bac3bbac87dfa93e84f08e6fde2ad459f5df3/graphics/metal/shaders/recipes.hpp) at `fa7c578`. The pipeline layouts and shading
model retain Cam396’s [Project Malum credit and MIT license](third_party/licenses/cam396.txt).
The [Mesa accessors](crates/graphics-metal/src/nir/mesa.rs) and [native fields](crates/graphics-metal/native/fixed.c)
carry forward the same credit from `crates/graphics-metal/native/nir.c` at `3ed04540`. The
[Rust HDMI mode planner](crates/driver-display/src/link.rs) and
[register access](crates/driver-display/src/link_ffi/mmio.rs) retain the same credit for the selected
[BCM2712 HDMI settings](https://github.com/nikhil-pandey/pectin/blob/4f471a1f5e98ead59c5d0035261435e8eb3f17f2/drivers/display/hdmi_kms_bcm2712.cpp). The [PHY port](crates/driver-display/src/link/phy.rs)
retains that credit for the [transmitter sequence](https://github.com/nikhil-pandey/pectin/blob/1082000a74cef8009ee25251be881f7df33f4fa4/drivers/display/phy_sequence.hpp)
at `1082000a`. The calibration, lane settings and [pixel pipeline](crates/driver-display/src/link/pipeline.rs)
retain it for `phy_sequence.hpp`, `output_signal.hpp`, `pixel_pipeline.hpp`, `rgb_identity.hpp` and
`core_positions.hpp` in [the display driver at `852edf0a`](https://github.com/nikhil-pandey/pectin/tree/852edf0ae14442ebb1eea4ceca46a4ff067e0ce8/drivers/display).
The [fixed renderer ports](crates/graphics-metal/README.md#fixed-function-render-lists) retain the same
credit for the layouts and GPU programs in [the original renderer](graphics/metal/renderer/) at `1082000a`
and `ae766158`. The [supertile calculation](crates/graphics-layout/src/lib.rs) moved from the
[V3D job encoder](crates/graphics-v3d/src/job/render.rs) at `ae766158` under the existing Mesa attribution.

The [Rust HDMI audio planner](crates/driver-audio/src/format.rs) translates stream setup from
[`hdmi_audio_bcm2712.cpp`](drivers/audio/hdmi_audio_bcm2712.cpp) and clock recovery from
[`hdmi_packets.hpp`](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/drivers/display/hdmi_packets.hpp) at `3d268fa`. It retains the
[format header’s](crates/driver-audio/native/format.hpp) references to
[Cam396’s Project Malum](https://github.com/Cam396/ProjectMalum/commit/bf11e5c) and the
[Raspberry Pi Linux HDMI driver](https://github.com/raspberrypi/linux/blob/ba32401d1a428be5a16e4900d03ec8334f8e5a42/drivers/gpu/drm/vc4/vc4_hdmi.c).

Thank you to the ravynOS community and the developers of the open-source projects below.

## Graphics and firmware

- **Mesa** provides the VideoCore VII compiler. The project adapts Mesa’s
  [V3D submission interface](graphics/v3d/mfv3d.h), [NIR options](graphics/v3d/nir_options.h),
  [command packing](https://github.com/nikhil-pandey/pectin/blob/4d9223880d8e13c8bc7c78044645cd78fd0f3d9c/graphics/v3d/mfv3d_cl.h), [render jobs](https://github.com/nikhil-pandey/pectin/blob/7231122977736e772723710c58f4d73f5a87c3bd/graphics/v3d/mfv3d_job.c) and
  [BC6H and BC7 tables](graphics/compiler/bc67.h). The [Rust job encoder](crates/graphics-v3d/src/job.rs)
  and [shared texture layout routines](crates/graphics-layout/src/lib.rs) adapt Mesa 26.3.2 Vulkan image
  and format handling and `src/broadcom/common/v3d_tiling.c`. The [Rust device record](crates/graphics-v3d/src/abi.rs)
  and [draw index selection](crates/graphics-v3d/src/device_ffi.rs) follow the fields and revision rule in
  Mesa 26.3.2 `src/broadcom/common/v3d_device_info.h`. The [Mesa 26.3.2 notices](third_party/licenses/mesa.txt)
  cover these adaptations from V3D, V3DV, Gallium and Mesa’s texture formats and the
  [compiler patches](third_party/mesa/patches/). See the [Mesa runtime notices](third_party/licenses/mesa-runtime.txt).
- The [shader pass adapter](https://github.com/nikhil-pandey/pectin/blob/873a302e276faf3eb7f3113f8415e2f6d4eadbe4/crates/graphics-compiler/native/nir_pass.h),
  [shared V3D cursor](https://github.com/nikhil-pandey/pectin/blob/873a302e276faf3eb7f3113f8415e2f6d4eadbe4/crates/graphics-v3d/native/nir_cursor.h) and
  [Rust traversal](crates/graphics-v3d/src/shader/nir/traversal.rs) adapt the pass wrappers in Mesa 26.3.2
  `src/compiler/nir/nir.h` and the instruction and intrinsic walks in `src/compiler/nir/nir_builder.h`.
  The [shader variables](crates/graphics-v3d/src/shader/nir/variables.rs) use the same Mesa revision's
  `src/compiler/nir/{nir.h,nir_defines.h}`, `src/compiler/list.h` and `src/compiler/glsl_types.h`.
  The [operand walk](crates/graphics-compiler/src/coarsen_ffi/edges.rs) follows the source order in
  `src/compiler/nir/nir_inline_helpers.h` (Copyright © 2014 Connor Abbott).
  See the [archive pin](third_party/mesa/build.sh) and [Mesa MIT notices](third_party/licenses/mesa.txt).
- The [color builder](crates/graphics-compositor/src/color_nir/primitives.rs) and
  [texture setup](crates/graphics-compositor/src/color_nir/texture.rs) use Mesa 26.3.2
  `src/compiler/nir/{nir.h,nir_builder.h,nir_builder_opcodes_h.py}`. The
  [color comparison](crates/graphics-compositor/src/color_nir/test_ffi.rs) uses `src/util/blob.h` and
  `src/compiler/nir/nir_serialize.h`. The [AIR builder](crates/graphics-air/src/nir/builder.rs) uses
  `src/compiler/list.h`, Copyright © 2008, 2010 Intel Corporation. See the
  [Mesa runtime notices](third_party/licenses/mesa-runtime.txt).
- [AIR graph storage](crates/graphics-air/src/llvm/graph.rs) uses the Mesa 26.3.2 builder and shader layouts from
  `src/compiler/nir/nir_builder.h` and `src/compiler/shader_info.h` (Copyright © 2016 Intel Corporation)
  and the pointer table entry layout from
  `src/util/hash_table.h` by Eric Anholt, Copyright © 2009,2012 Intel Corporation. See the
  [Mesa runtime notices](third_party/licenses/mesa-runtime.txt).
- The [Rust binning commands](crates/graphics-v3d/src/job/pack.rs) and [job setup](crates/graphics-v3d/src/job/setup.rs)
  follow Mesa 26.3.2 `src/broadcom/cle/v3d_packet.xml`, `src/broadcom/vulkan/v3dvx_cmd_buffer.c` and
  `src/gallium/drivers/v3d/v3d_job.c` through Pectin's native job encoder. The Mesa MIT notices above apply.
- The [render list](crates/graphics-v3d/src/job/finish.rs), [tile commands](crates/graphics-v3d/src/job/tile.rs)
  and [render target formats](crates/graphics-v3d/src/job/target.rs) adapt the native job encoder from Mesa
  26.3.2 `v3dvx_cmd_buffer.c`, `v3dx_rcl.c`, `v3dvx_device.c`, `v3dvx_formats.c`, `v3d_util.c` and
  `v3d_packet.xml`. The Mesa MIT notices above apply.
- The [Rust RGB9E5 packer](crates/graphics-v3d/src/job/rgb9e5.rs) translates Mesa 26.3.2
  `src/util/format_rgb9e5.h` by Marek Olšák (2011). It retains the MIT notice and uses Rust bit conversions
  for clamping and exponent selection. See the [Mesa runtime notices](third_party/licenses/mesa-runtime.txt).
- The [packet workload](crates/graphics-v3d/src/device_test/packets.rs) calls the original Mesa 26.3.2 packers
  through the [fixture declarations](tests/graphics/job_packets.h). The [test build](third_party/mesa/mesa.BUILD.bazel)
  extracts the required definitions from `src/util/macros.h` (Intel, 2014), `src/util/u_math.h` (VMware, 2008)
  and `src/util/bitpack_helpers.h` (Intel, 2016). It preserves the original notices, supplies inline declarations
  and removes unused parameter annotations. These helpers are test-only.
- [Rust draw encoding](crates/graphics-v3d/src/job/draw.rs), [shader records](crates/graphics-v3d/src/job/draw/records.rs),
  [binning](crates/graphics-v3d/src/job/draw/binning.rs) and [uniform streams](crates/graphics-v3d/src/job/uniform.rs)
  follow the native job encoder and Mesa 26.3.2 `v3dx_draw.c`, `v3dx_emit.c`, `v3dvx_cmd_buffer.c` and
  `v3d_packet.xml` under the same Mesa MIT notices.
- [Rust compute dispatch](crates/graphics-v3d/src/compute.rs) adapts Mesa 26.3.2 `v3dv_cmd_buffer.c`,
  `nir_to_vir.c` and `src/broadcom/common/v3d_csd.h`. The [shared texture and sampler encoder](crates/graphics-v3d/src/job/texture.rs)
  adapts `v3dvx_image.c`, `v3dvx_device.c` and `src/broadcom/cle/v3d_packet.xml` through the same native encoder.
- **LLVM** provides the compiler infrastructure for [Metal shader translation](graphics/compiler/). The [LLVM and compiler-rt notices](third_party/licenses/llvm.txt) include the Unicode, OpenBSD, MD5 and xxHash notices for the statically linked LLVM Support library.
- **Trusted Firmware-A** provides the Raspberry Pi startup code used by the [timebase patch](third_party/tf-a/timebase.patch). See the [TF-A 2.16.0 notices](third_party/licenses/tf-a.txt) and [runtime component notices](third_party/licenses/tf-a-runtime.txt).
- **RPi-Distro** packages the [Wi-Fi firmware](https://github.com/RPi-Distro/firmware-nonfree/blob/ebc0604ca8fdb9be70de35de546a665c4b150788/debian/copyright#L597-L599) and [Bluetooth firmware](https://github.com/RPi-Distro/bluez-firmware/blob/6851250bf9d51ff50e3c5b2cf2111e2419d4335b/debian/copyright#L6-L12). See the [Cypress terms](third_party/licenses/cypress.txt) and [Broadcom notice](third_party/licenses/broadcom.txt).

## Camera

The twelve settings in [the IMX219 tuning table](crates/driver-camera/src/sensor.rs) are adapted from [Zephyr’s IMX219 driver](https://github.com/zephyrproject-rtos/zephyr/blob/b1f715b45efc9d36f757394d7128609842fdc76c/drivers/video/imx219.c#L118-L140), copyright 2022–2023 Circuit Valley and 2024–2025 tinyVision.ai Inc., under the [Apache License 2.0](third_party/licenses/zephyr.txt).

The [Rust sensor sequencer](crates/driver-camera/src/sensor.rs) retains these settings and their notices
from Pectin’s C++ camera driver at `fa7c578`.

## Rust

The [pctl](crates/tools-lab/README.md) controller CLI uses clap, anstream, anstyle, terminal_size,
textwrap, serde and toml.
The [CLI dependency notices](crates/tools-lab/THIRD_PARTY_NOTICES.txt) cover the Rust crates resolved for this tool.
Keep these notices with separately distributed pctl builds. The CLI runs on the controller outside the Pi runtime.

The [board identity code](crates/platform-bcm2712/src/identity.rs), decoder and graphics stack use the Rust
standard libraries, as do the fan, real-time clock, power, HEVC and
[expansion header drivers](docs/rust-migration.md#phase-13-expansion-header). The
[NVRAM and kernel runtime ports](docs/rust-migration.md#phase-14-nvram-and-kernel-runtime) and the
[USB, Ethernet and Bluetooth ports](docs/rust-migration.md#phase-15-usb-ethernet-and-bluetooth) use Rust’s `core` library.
The bundle includes the [MIT notice](third_party/licenses/rust.txt) from the [pinned Rust distribution](rust-toolchain.toml).

## HEVC

- The decoder uses the [HM-16.22 reference tables](https://vcgit.hhi.fraunhofer.de/jct-vc/HM/-/blob/HM-16.22/source/Lib/TLibCommon/ContextTables.h). Those tables supply the [CABAC initialization values](crates/hevc-bitstream/src/cabac.rs), copyright 2010–2020 ITU/ISO/IEC, under the [HM BSD license](third_party/licenses/hm.txt). The [table generator](crates/hevc-bitstream/src/generate_contexts.rs) checks the source header’s SHA-256 digest. The Rust table retains all 154 rows, in order, from `media/hevc/lib/cabac.h` at `b3735588`.
- **WebKit** provides the two interface headers used to build the VideoToolbox provider. The [Rust class records](crates/hevc-videotoolbox/src/provider_ffi/classes.rs) follow the field order in `CMBaseObjectSPI.h` and `VTVideoDecoderSPI.h`. The headers are [external build inputs](docs/runtime.md#local-prerequisites) from a [pinned WebKit revision](media/hevc/spi/WEBKIT.rev), copyright 2020 Apple Inc. See [Apple’s two-clause notice](third_party/licenses/webkit.txt).

## Board pictures

The picture of the Raspberry Pi 5 in [PectinTypes.bundle](platform/PectinTypes.bundle/) is rendered from Raspberry Pi’s [3D model](https://pip-assets.raspberrypi.com/categories/892-raspberry-pi-5/documents/RP-010082-CA-1-rpi-5%203D%20STEP%20-%20With%20Graphics%20large%20file.zip) (SHA-256 `1b38b554a317411bc60604f066ae004273e6c857778ecf997925ea0b56b44e0b`), copyright 2026 Raspberry Pi Ltd, under the [MIT license](third_party/licenses/raspberry-pi.txt), with a circle in place of the logo.

## Guided installer

The installer builds [Cam396’s APFS volume helper](https://github.com/Cam396/ProjectMalum/blob/2ef08c9931a2e3b185496e7c0b7191d1db89caf1/malum-xlate/apfs_grow.c) under the [MIT license](third_party/licenses/cam396.txt).

The installer uses [blacktop/ipsw](https://github.com/blacktop/ipsw) to open Apple’s encrypted images. [Raspberry Pi](https://github.com/raspberrypi/firmware) supplies the device trees and the BCM2712 D0 overlay. RPi-Distro maintains the [wireless](https://github.com/RPi-Distro/firmware-nonfree) and [Bluetooth](https://github.com/RPi-Distro/bluez-firmware) firmware packages.

## Licensing

The [MIT license](LICENSE) covers original pectin code and documentation. Third-party components retain their own terms. The [license directory](third_party/licenses/) contains the notices included in the signed Metal bundle. See [runtime distribution](docs/runtime.md#runtime-distribution) for the scope of those notices and the separate restrictions on Apple software and firmware.
