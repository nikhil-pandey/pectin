# Verify Pectin on a Raspberry Pi 5

Run this guide only after the entire [Rust code migration](../../docs/rust-migration.md#scope-and-status) and
host checks are complete. Use the 8 GB Pi 5 as the reference board for final verification.
The first run checks boot, login, CPU emulation and hardware rendering. A desktop alone cannot verify every port.
Keep the [earlier hardware results](../../docs/status.md) separate from results for the build under test.

## Prepare a USB drive on the Mac

Follow the [installer guide](../../tools/prepare/README.md) on an Apple silicon Mac. From the repository root,
record the revision and any local changes. Identify a spare drive with 512-byte logical sectors and at least 32 GB.

```sh
git rev-parse HEAD
git status --short
./pectin-prepare drives
```

**Preparation erases the entire selected drive.** Check its model, capacity and partitions before confirming.
This example uses a local 26B131 restore image, a password-protected administrator and SSH on a trusted network.
Adjust the IPSW path and decline Intel support for this run.

```sh
./pectin-prepare --ipsw ~/Downloads/UniversalMac_27.2.1_26B131_Restore.ipsw \
  --account pectin --ssh --hdmi-boot logo --uart-log verbose --uart-console debug
```

The installer checks the source fingerprint before reusing its cached build. To deploy a specific
[verified runtime](../../tools/prepare/README.md#other-commands), add `--runtime build/output` after confirming
it came from the intended sources. Save the build manifest with the run. Let drive verification and ejection finish.

## Capture the first boot

1. With the Pi off, connect the [Debug Probe](https://www.raspberrypi.com/documentation/microcontrollers/debug-probe.html)
   **U** port to the dedicated three-pin UART connector using the JST cable. Connect the probe to the Mac over USB.
2. Connect HDMI0 and USB input. For a [Comet GL-RM1](https://docs.gl-inet.com/kvm/en/user_guide/gl-rm1/quick_setup_guide/),
   connect HDMI0 to **HD IN** and a Pi USB port to **USB-Device**. Power the Comet separately. Connect both
   the Pi and Comet to the same trusted LAN over Ethernet so Wi-Fi testing leaves remote access available.
3. Connect the prepared drive as the only boot medium. Start [UART recording](../../docs/uart.md#capture-a-boot-log)
   on the Mac at **115200 baud, 8N1, no flow control**, then power on the Pi. Save the firmware handoff, kernel
   startup and root mount messages. If startup stops, record the last serial message, HDMI state and elapsed time.
4. Allow at least 15 minutes for [first startup](../../tools/prepare/README.md#first-startup). The progress bar
   can pause and verbose UART can slow startup. Complete setup, sign in and check Finder, keyboard and pointer.
5. Connect with `ssh pectin@<Pi-address>` and check `sw_vers -buildVersion` reports `26B131`. Check the startup
   disk with `diskutil info /`. [Restart](../../docs/runtime.md#restarting-a-test-board) and verify login and SSH again.

## Run the first five probes

Build on the Mac from the same checkout with the [graphics prerequisites](../../docs/runtime.md#local-prerequisites).
The example uses the inputs from a source installation of 26B131. For a manual build, point `PECTIN_INPUTS`
at its input directory instead. Replace `<Pi-address>` with the Pi's Ethernet address.

```sh
make gpu-test PECTIN_INPUTS="$PWD/build/prepare/26B131/inputs"
bash tests/pi/build-fixed.sh
probes=$(mktemp -d "build/tests/pi-$(git rev-parse --short HEAD).XXXXXX")
bazelisk build -c opt //crates/tools-pi:instructions
cp bazel-bin/crates/tools-pi/instructions "$probes/"
xcrun clang -O2 -fobjc-arc tests/pi/capabilities.m -framework Metal -framework Foundation -o "$probes/capabilities"
xcrun clang -O2 -fobjc-arc tests/pi/queue.m -framework Metal -framework Foundation -framework IOKit -o "$probes/queue"
cp build/tests/fixed/probe "$probes/fixed"
cp build/graphics/out/bin/pectin-gpu-test "$probes/"
scp -r "$probes" 'pectin@<Pi-address>:'
```

On the **Pi**, enter the copied directory. Run each command separately and record output and exit status.
All should exit zero. Run each [capability group](capabilities.m) in its own process.

```sh
./instructions
./capabilities families
./capabilities features
./capabilities textures
./capabilities limits
./capabilities architecture
./fixed > fixed.bgra
./queue
./pectin-gpu-test
```

- [Instructions](../../crates/tools-pi/README.md#instructions) should report `All checks passed`. Two child processes deliberately
  trigger `SIGBUS` to test fault handling. Use the parent’s verdict.
- The capability checks should each print `PASS`. The [fixed scene probe](../../crates/graphics-metal/src/fixed_test/scene.rs)
  writes binary frames to stdout and reports pixel checks on stderr. Look for each pipeline and the clipped draw to pass.
- [Queue](queue.m) should identify V3D and report zero mismatches. Run the [GPU diagnostic](../../crates/tools-gpu-test/README.md)
  without `--offline` to submit jobs and check hardware readback. Keep stdout writable during the run
  ([P002](../../docs/issues/open/002-gpu-output-failure.md)).

## Reference board verification matrix

Use these sessions for [Phase 22](../../docs/rust-retirement.md). The last saved Pi status showed a 4 GB Pi 5 on
26B131. No candidate was deployed in that check. The [earlier login and SSH result](../../docs/issues/fixed/059-usb-capability-read.md)
also predates the current ports. All rows below await evidence from a standard **8 GB Raspberry Pi 5**.

Share a boot where possible. Start with the USB installation above and keep Ethernet connected during radio tests.
Use the [hardware issue list](../../docs/issues/README.md#hardware-checks) for the individual failure conditions.
Replace **Pending** with a linked result and date. Split a row when only some operations pass, fail or remain blocked.

| Session and migration phases | Run together | Evidence for the exercised operations | Result |
| --- | --- | --- | --- |
| Cold boot and restart · 12, 14, 15, 21 | [Capture both boots](#capture-the-first-boot). Compare the prepared layout, root, serial and fan settings with the running system. Check both USB controllers, keyboard, pointer and a second USB drive. | One board discovery per boot, two `AppleUSBXHCIPCI` instances, working input and transfers, matching root and keystore. Confirm NVRAM registration and reads, `PectinNVMode=persistent` on `PectinNVStoreEAN` and journal reload after restart. | Pending |
| Firmware and CPU · 9, 12 | Compare [board identity](../../docs/rust-migration.md#phase-12-board-identity) with firmware and System Information. Run `instructions` from the [first five probes](#run-the-first-five-probes). | Record model, RAM, board picture, chip revision, RP1 discovery, DMA windows and mailbox replies. Save the parent verdict and evidence of interrupt delivery and exception return under load. | Pending |
| Desktop and GPU · 5–8, 18, 20 | Run the other four probes above with the signed Metal bundle. Start concurrent cold draws, resize windows and change scaling. Repeat under memory pressure. | Record GPU identity, pixels, readback, queue mismatches, counters and buffer release. Trace WindowServer initialization and duplicate compilation. Record signal handling, watchdog and allocation recovery only when observed. | Pending |
| Metal clients · 5–7, 20 | Run [arithmetic](arithmetic.m), [argument buffers](argument_buffer.m), [mip views](mip_views.m), [enqueue order](order.m) and [concurrent readers](readers.m). | Save compute results, mip colors, transfer counts and ordering errors. Check visible functions and reflection in a client. Record nested views, blit bounds and [layered attachments](../../docs/issues/open/083-metal-attachment-layers.md) separately. | Pending |
| Displays and sound · 7, 14, 16, 18 | During playback, hot-plug a second display, extend the desktop, change refresh rate and audio format, move the cursor across screens and query color inversion concurrently. | Record modes, HDR where supported, cursor, flips, audio rate and channels before and after each change. Check [format refresh](../../docs/issues/open/054-hdmi-format-refresh.md). Add-on scanout needs the corresponding display hardware. | Pending |
| HEVC · 1–4, 16 | Play and seek with the signed bundle. Switch from 8-bit to 10-bit with output queued, then close the player. Record the selected engine for each run. | Confirm live hardware submission, decoded frames, pacing, callback completion and teardown. Check software decoding separately. If stalled, capture feeder and callback stacks for [P050](../../docs/issues/open/050-hevc-format-reentry.md). | Pending |
| Power and cooling · 11–12 | Sample login, desktop, lock screen, sustained load and cooldown with a working fan. Follow the [cooling guide](../../docs/cooling.md). Test a short power button press. | Compare firmware curve, temperature, duty, RPM, manual release back to automatic, clock residency, rails, LED activity and UART versus registry counters. Expect one key down and one up with matching hold time. | Pending |
| Network and input · 15, 19 | Try the first WPA2 join after firmware startup, reconnect and transfer in both directions while pairing and using a Bluetooth mouse. Toggle Bluetooth and restart. Test Ethernet cable recovery separately. | Record association, concurrent transmit and retry, mouse input and retained pairing. Record Ethernet speed, duplex, MTU, bidirectional transfers and SSH recovery. | Pending |

### Sessions requiring another setup

Build the [storage and expansion header diagnostics](../../crates/tools-pi/README.md) on the Mac and copy the
commands to the Pi for the corresponding session.

| Setup and migration phases | Check and evidence | Result |
| --- | --- | --- |
| SD and NVMe drives · 14, 15, 17, 21 | Repeat the boot, root, USB input, restart and sustained I/O checks per medium, including USB. Run [raw reads](../../crates/tools-pi/README.md#raw-disk-reads) against an unchanged range of the identified disk. Expect `PASS`. Run [NVMe SMART](../../crates/tools-pi/README.md#nvme-smart) with the NVMe disk’s BSD name and retain the health report. | Pending |
| Expansion header · 13–14 | Follow the [four header checks](../../docs/rust-migration.md#phase-13-expansion-header) in order with [`header-io`](../../crates/tools-pi/README.md#expansion-header). Check controller isolation, GPIO17, I²C1 NACK at `0x44`, four SPI0 bytes at 1 MHz and logged-out denial. Power down before jumpering only pins 8 and 10 for the 512-byte UART0 loopback. | Pending |
| RTC · 11 | Compare calendar and monotonic time across restart and power loss with and without a [backup cell](../../docs/runtime.md#device-trees). Record voltage, network correction and preservation of an enabled alarm. | Pending |
| CAM0 · 16 | Exercise [camera controls](../../docs/issues/fixed/074-camera-control-buffer.md) and stream at full and half resolution under load. Check output after format changes and correlate conversion times with [DMA slot reuse](../../docs/issues/open/076-camera-frame-ownership.md). | Pending |
| Intel support · 9 | Use a separate [Rosetta installation](../../docs/rosetta.md) on a drive of at least 64 GB. Select Intel support during build and preparation. Verify [both translator hooks](../../docs/issues/fixed/014-rosetta-history.md), launch Intel apps and record EL1 emulation results. | Pending |

### Limits and recording results

A successful normal run leaves unobserved failure paths open. For example, SMART and throughput cannot establish
[which consumer completes a polled request](../../docs/issues/open/073-nvme-polled-completions.md). Trace queue head,
phase, command ID and consumer with interrupts enabled. Journal reload cannot show whether macOS retries a
[failed NVRAM sync](../../docs/issues/open/065-nvram-sync-status.md). Record a missing trigger, trace or fixture as
blocked for that operation. The [memory layout comparison](../../docs/issues/open/066-boot-memory-layout.md) also
needs a 4 GB board and runs with and without HDMI.

For timing and memory comparisons, match C and Rust builds on the same Pi, drive, clips and
[UART settings](../../docs/uart.md#choose-how-much-to-log). Repeat cold and warm runs. Record queue wait, hardware
completion, picture cost, dropped frames and resident memory.

In the [relevant issue](../../docs/issues/README.md#updating-the-tracker) or [hardware results](../../docs/status.md),
record the date, revision and local changes, runtime manifest identifier, OS and firmware builds, board, RAM,
drive, peripherals, command or action, expected and actual result, exit status and outstanding checks.
Keep raw logs, captures and media out of Git. Link the result to the exercised operations in the
[file map](../../docs/rust-migration.md#migration-order-and-file-map) and
[driver map](../../docs/rust-migration.md#driver-and-metal-source-map). Check both consumers of shared code.
Record host-only checks and [native adapter moves](../../docs/rust-migration.md#phase-10-native-adapters)
separately. Apply the [port checklist](../../docs/rust-migration.md#verification-checklist-for-each-port)
and [retirement criteria](../../docs/rust-retirement.md) before changing retirement status.
