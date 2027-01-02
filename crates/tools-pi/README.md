# Pectin instruction, storage and expansion header diagnostics

Build these commands on an Apple silicon Mac with Xcode and Bazel. Copy the executables from
`bazel-bin/crates/tools-pi/` to the Pi for the [final hardware checks](../../tests/pi/README.md).
Defer execution until the full migration and host checks are complete.

```sh
bazelisk build -c opt //crates/tools-pi:instructions //crates/tools-pi:raw-read \
  //crates/tools-pi:nvme-smart //crates/tools-pi:header-io
```

The storage and expansion header commands replace [the C probes at `0b0f89f6`](https://github.com/nikhil-pandey/pectin/tree/0b0f89f6/tests/pi).
Each executable keeps its own arguments, privileges and exit status.

## Instructions

Run `./instructions` without special privileges. The [ARM64 workload](src/instructions.rs) replaces
[`instructions.c` at `f90425c6`](https://github.com/nikhil-pandey/pectin/blob/f90425c6/tests/pi/instructions.c).
The parent forks nine child processes. It checks unaligned operations at seven offsets, four threads adding
200,000 times each and copy-on-write isolation. Each of the two deliberate faults must terminate its child with
`SIGBUS`. One addition crosses a 16-byte boundary and the other targets a read-only mapping.

The [Accelerate checks](src/instructions/blas.rs) compare complex scaling and two unconjugated rank-one updates
against independently computed values. The last two children report timing for aligned and unaligned additions
and 200 calls to `cblas_zscal` on 256 values. Use the parent's verdict. Expect `All checks passed` and exit 0.
A failed check returns 1. Cargo builds outside ARM64 macOS report the platform requirement and exit 2.

## Raw disk reads

`sudo ./raw-read /dev/rdiskN <MiB from the start> [rounds]` opens the identified raw disk read-only.
Choose a 64 KiB range that will remain unchanged, such as part of the BOOT partition. The offset is relative to the
start of the selected disk. Each of 11 buffer offsets gets 2,000 rounds by default.

The [workload](src/raw_read.rs) compares each read against a page-aligned reference while a thread writes the
two neighboring bytes in memory. It reports damaged reads, the first mismatch, read errors and lost writes.
Exit 0 means `PASS`, 1 means `FAIL`, and 2 indicates a setup problem or a changed reference range.

## NVMe SMART

`./nvme-smart diskN` takes a BSD disk name. Run it as a regular user with access to the SMART plug-in.
The [read-only probe](src/nvme_smart/report.rs) checks the parent block device's SMART property, reports health
counters, identifies the controller and namespace 1, and compares all 512 health bytes with log page 2.
Exit 0 means the samples agreed, 1 indicates failure and 2 indicates an argument or platform error.

The [native bindings](src/nvme_smart/native.rs) use Apple's
[IOCFPlugIn interface](https://github.com/apple-oss-distributions/IOKitUser/blob/main/IOCFPlugIn.h),
[IOKit service ownership rules](https://github.com/apple-oss-distributions/IOKitUser/blob/main/IOKitLib.h)
and the original health interface prefix used by Stats and smartmontools.

## Expansion header

Use the [standard controller configuration](../../docs/header.md#controller-discovery) with UART0, I²C1 and SPI0
enabled. Start with the header empty and follow the [four checks](../../docs/rust-migration.md#phase-13-expansion-header)
in order. All modes check the parent and controller isolation using the [RP1 interface](../../drivers/gpio/RP1IO.h).

1. `./header-io` opens UART0, sets 115200 baud 8N1, reads back the speed and closes the port.
2. `./header-io --empty-header` runs as the desktop user. It drives GPIO17, checks pulls, edge timeout and
   exclusive ownership, requests a byte at I²C address `0x44` and transfers four SPI0 bytes at 1 MHz on CE0.
3. `./header-io --logged-out` runs over SSH as a non-root user signed out of the desktop. The GPIO claim must fail.
4. Power down before connecting only physical pins 8 and 10. After boot, `./header-io --loopback` sends and
   verifies 512 UART bytes.

The [header probe](src/header_io/probe.rs) exits 0 on success and 1 on a failed check. A 12-second process alarm
limits stalls. Both IOKit commands exit 2 on non-macOS Cargo builds.
