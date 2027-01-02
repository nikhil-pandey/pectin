# Pectin HEVC provider

The ARM64 Metal plug-in links `//crates/hevc-videotoolbox`. The [Rust provider](src/provider_ffi.rs)
checks the process name, registers for dyld notifications outside WindowServer, resolves image paths and
owns the logger and [VideoToolbox class records](src/provider_ffi/classes.rs). The eight callback addresses
are private to the records. The [native adapter](native/provider_spi.c) checks SDK and pinned WebKit
declarations, supplies CFSTR literals and the os_log format, and pulls the Rust entry point into the bundle
through its constructor. The Intel Metal slice omits this provider. The [Cargo manifest](Cargo.toml) and
[Bazel target](BUILD.bazel) select the decoder and layout dependencies for ARM64 production only.
The engine workload uses both dependencies on ARM64 and Intel.

The provider lends its CoreMedia storage to the [engine](src/engine_ffi.rs). The engine holds the address
through the last nested emission and avoids borrowing the whole provider during reentry. It drops the queue
lock for frame delivery. Software sessions own independent references for the block and the completion
callback. A rejected decode can still complete inline, so the session mutex protects the choice between
callback release and draining the remaining references on close.

The [kernel client](src/kern_ffi.rs) owns its port. Its [session](src/engine_kernel.rs) closes before
unmapping the frame and bitstream buffers, including after a partial allocation. The job header and FIFO
remain adjacent in the same allocation for the variable-length IOKit submission.

## Host comparisons

Run `bazel test --config=ci //crates/hevc-videotoolbox:tests`. The `engine_test` target runs two direct Rust workloads.

- The [engine workload](src/engine/tests.rs) checks 165 emissions, 161 software submissions, eight simulated
  hardware jobs and 38,021 bytes of commands and inputs. It uses a [scripted device](src/engine/tests/iokit.rs)
  in place of the [native imports](src/platform.rs). It assembles the expected wire bytes from the standalone
  decoder, which has a separate [decoder comparison](../hevc-bitstream/src/decoder_test.rs).
- The [replay workload](src/ffi/tests.rs) covers 29,699 samples, snapshot retention, replacement at capacity,
  image release counts and the 48 MiB history limit.

The [kernel workload](src/kernel_test.rs) checks all ten client operations against an independent
[IOKit script](src/kernel_test/iokit.rs). It checks the call order for partial mappings, the submitted bytes
through 8,192 FIFO entries, and all 72 wait replies with and without a duration output.
[Build assertions](test_support/layout.rs) compare the Rust record sizes and offsets with the kernel header
and check IOKit constants against the target SDK on macOS.

The [software workload](src/software_test.rs) scripts 14 scenarios and checks session numbers, errors,
callback timing and ownership. Its [Rust framework mock](src/software_test/framework.rs) replaces
[`software_framework.c` at 55bfa30b](https://github.com/nikhil-pandey/pectin/blob/55bfa30b/tests/hevc/software_framework.c).
The resolver compares all nine function addresses and three global addresses from `dlsym` with the test
executable's exports. The test table and packed callback records hold Rust function pointers. Production
retains the native framework ABI. The mock checks factory state on a separate thread and covers inline,
deferred and background delivery. [Rust assertions](src/software.rs) cover status values and timing records
on every host. The [layout check](test_support/layout.rs) compares the constants and records with the macOS
SDK and provides each host's pthread mutex initializer for byte comparison with the Rust resolver.

The ARM64 [SAND workload](src/sand_test.rs) runs two passes of 4,000 random pictures. It reads each 8-bit
or packed 10-bit sample independently, checks untouched stride padding and places the last byte of each
input and output plane against a [guard page](src/sand_test/guarded.rs). The second pass also compares
random bands with a whole-frame conversion. Both passes check empty inputs and oversized rectangles.
On Apple silicon, `bazel run --config=release //crates/hevc-videotoolbox:sand -- 4000 check` runs the first
pass. Omit `check` to also [time conversions](src/sand_test/timing.rs) into eight rotating CoreVideo buffers
at 1080p and 2160p, with full frames and 64-row bands.

The [provider workload](src/provider_test.rs) checks all session counters, the output format and every byte of
both cropped planes against fixed expectations. The [registration and session script](src/provider_test/workload.rs)
repeats the Rust installation routine with two process names. Its [framework mock](src/provider_test/framework.rs)
reads independent class prefixes, checks all eight slots and compares 28 function and eight key addresses with the process's
`dlsym` results. It calls the Rust implementations directly, including the [engine and software callbacks](src/provider_test/session.rs).
The Metal build continues to check its SDK constants and pinned WebKit declarations in the native adapter.
See [the C workload at `7fe014b1`](https://github.com/nikhil-pandey/pectin/blob/7fe014b1/tests/hevc/provider_framework.c)
for the original script and `4aab686b` for the C provider and plug-in hook used in the earlier comparison.
For upstream comparisons, see `media/hevc/src/engine.c` and `media/hevc/src/kept.c` at `8b9bac3b`.
The last versions of `media/hevc/src/kern_v3d.c`, `media/hevc/src/software.c`, `tests/hevc/kern_parity.c`
and `tests/hevc/software_parity.c` are at `93653ac9`.
See `3248f95e` for `media/hevc/src/sand.c`, `tests/hevc/sand_check.c`, `tests/hevc/sand_check.h`
and `tests/hevc/sand.m`. The original layout checks and the engine, sample, SAND and software headers
are at `7fe014b1`. The [engine](src/engine_client.rs) and [sample](src/sample_abi.rs) modules retain their
size, alignment and field checks.

These checks cover host behavior. Hardware submission, playback, callback timing and session teardown still
need final Pi verification.
