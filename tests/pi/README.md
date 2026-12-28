# Verify Pectin on a Raspberry Pi 5

Use the 8 GB Pi 5 as the reference board for the [Rust migration](../../docs/rust-migration.md#scope-and-status).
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
xcrun clang -O2 -mcpu=apple-m1 tests/pi/instructions.c -framework Accelerate -o "$probes/instructions"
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

- [Instructions](instructions.c) should report `All checks passed`. Two child processes deliberately trigger
  `SIGBUS` to test fault handling. Use the parent’s verdict.
- The capability checks should each print `PASS`. The [fixed scene probe](fixed.c) writes binary frames to
  stdout and reports pixel checks on stderr. Look for each pipeline and the clipped draw to pass.
- [Queue](queue.m) should identify V3D and report zero mismatches. Run the [GPU diagnostic](../../crates/tools-gpu-test/README.md)
  without `--offline` to submit jobs and check hardware readback. Keep stdout writable during the run
  ([P002](../../docs/issues/open/002-gpu-output-failure.md)).

## Follow up on hardware

Use the [pending issue list](../../docs/issues/README.md#hardware-checks) for the individual checks and expected
results. A passing probe covers only the paths it exercised.

| Workload | Evidence to collect |
| --- | --- |
| WindowServer and V3D | Try concurrent cold draws, window resizing and scaling. Trace initialization and duplicate compilation. Check allocation recovery under memory pressure. |
| HEVC | Play, seek, switch from 8-bit to 10-bit with output queued, then close the player. If playback stalls, capture feeder and callback stacks for [P050](../../docs/issues/open/050-hevc-format-reentry.md). |
| Timing and memory | Compare matched C and Rust builds on the same Pi, drive and clips. Repeat cold and warm runs with the same [UART settings](../../docs/uart.md#choose-how-much-to-log). Record queue wait, hardware completion, picture cost, dropped frames and resident memory during repeated probes. |
| Peripherals and stability | Check HDMI audio through display changes, the first WPA2 join after firmware startup, Bluetooth, USB and cooling under load. Repeat cold boots and restarts. |
| Intel apps | Use a separate [Rosetta installation](../../docs/rosetta.md) on a drive of at least 64 GB. Select Intel support during both build and preparation. |

Record the date, revision, local changes, OS build, board, RAM, drive, peripherals, workload and observed result
in the [relevant issue](../../docs/issues/README.md#updating-the-tracker) or [hardware results](../../docs/status.md).
Keep raw logs, captures and media out of Git. Update the [file map](../../docs/rust-migration.md#migration-order-and-file-map)
only for components whose [verification checklist](../../docs/rust-migration.md#verification-checklist-for-each-port)
is satisfied.
