# Follow a boot and test kernels with pctl

Run [pctl](src/main.rs) on a Mac or Linux controller. A USB Debug Probe is enough to watch a Pi boot offline.
To deploy kernels, [prepare a recovery card on a Mac](#prepare-the-files-on-the-mac) once. Either controller
can then stage a compatible kernel and request a trial boot.

## Use a Linux controller

Build pctl on the controller with Bazel and a C++ toolchain. For UART, install `lsof` and GNU `stty`.
Recovery commands need the OpenSSH client and deployment also uses GNU `sha256sum`. On Debian and Ubuntu
the runtime packages are `lsof`, `coreutils` and `openssh-client`.

Connect the [Debug Probe](https://www.raspberrypi.com/documentation/microcontrollers/debug-probe.html) to
the server. Check that your account has access to the listed device, typically `/dev/ttyACM0`. The
[Linux adapter](src/linux.rs) checks the USB parent in [sysfs](https://docs.kernel.org/admin-guide/sysfs-rules.html)
against the [probe's USB IDs](https://github.com/raspberrypi/debugprobe/blob/master/src/usb_descriptors.c).
Other serial devices are ignored.

For a remote lab, SSH into the controller and run the commands below there. Use the same account for capture,
notes and recovery commands so they share one log and clock. To keep recording across SSH disconnects, run
`pctl uart capture` in a persistent terminal on the server and use `pctl logs -f` when you reconnect.
The Comet has its own network connection and stays attached to the Pi's HDMI and USB ports.

## Follow a boot

Connect the [Debug Probe](../../.agents/skills/pectin-debug-probe/SKILL.md) to the Pi's debug UART and controller.
From the checkout root, run these commands before powering on the Pi.

```sh
bazel build //crates/tools-lab:pctl
bazel-bin/crates/tools-lab/pctl uart list
bazel-bin/crates/tools-lab/pctl logs -f
```

With one idle Raspberry Pi Debug Probe, wait for `pctl: recording live UART on` and the current port after
the saved events. An earlier timestamped connection message only describes a past event. Leave this pane running.
It reads at 115200 baud, 8N1, without flow control. The Pi's [boot settings](../../docs/uart.md) determine how
much it prints. Each `RPi: BOOTSYS` firmware banner starts a new boot in the display.

The log combines serial output, recovery commands and their results, and your notes. It records the recovery
handler's fixed error messages. Other SSH diagnostics stay in the terminal. Try these commands in another pane.

```sh
PCTL=bazel-bin/crates/tools-lab/pctl
"$PCTL" mark "Connected USB SSD"
"$PCTL" logs --since 5m
"$PCTL" logs --source uart -n 50
"$PCTL" logs --json
```

`logs` shows the last 100 matching events. `--since` shows the whole requested window within the retained log
unless you also supply `-n`. Use `logs --follow -n 0` for just new events. The timestamps show when the controller
recorded each event in UTC. Serial buffering adds delay. Use timestamps from the Pi for timing within a boot.

### Choose the reader

- `pctl uart list` shows ports and readers. pctl checks for other readers at startup. Opening a different
  serial program during capture can still split the data. To switch from `cat`, stop it between trials and
  start `pctl logs -f` again.
- With several probes, run `pctl uart capture PORT` using the listed device path. This records in the
  foreground. Use `pctl logs -f` in a separate pane to view the log.
- Only one pctl process records UART at a time. Other followers read the same log. Ctrl-C in the recording
  pane stops capture. Restart a follower to start a new capture. If a connected probe is unplugged, the
  recorder waits for the same USB serial number to return when available.

The private log lives in `~/Library/Logs/Pectin/` on macOS. Linux uses
[`$XDG_STATE_HOME/pectin/`](https://specifications.freedesktop.org/basedir/latest/), normally
`~/.local/state/pectin/`. The controller keeps `events.jsonl` and one previous file,
`events.1.jsonl`, up to 8 MiB each. Save relevant evidence before it rotates. Keep raw output local.
`--json` includes Unix milliseconds (`time_ms`), source, kind and message. UART messages retain their line
endings. Partial output is recorded after 100 ms of silence or at 16 KiB. For invalid UTF-8, `raw_hex`
preserves the original bytes.

## Test a kernel

Use a dedicated Pi 5, DHCP over Ethernet or [provisioned Wi-Fi](#optional-recovery-wi-fi), a Debug Probe and
a controller with a route to the Pi. The Rust CLI controls the Pi's Linux recovery environment in RAM.
It stages Pectin kernels on the SD card's FAT partition. Linux never mounts APFS. Keep the card, recovery
archive and SSH host key private. This is an experimental lab setup for a trusted network.

## Choose a lab connection

| Task | Use | What to check |
| --- | --- | --- |
| Identify the running OS, capture a panic or find the recovery address | [Debug Probe](../../.agents/skills/pectin-debug-probe/SKILL.md) | Read UART from the latest reset. It works before networking and through a crash. |
| Check the card, stage a kernel or request one boot | [pctl](../../.agents/skills/pectin-pctl/SKILL.md) | Use the Pi's current Linux recovery lease on Ethernet or Wi-Fi. |
| Inspect drivers, copy probes or run hardware tests | [macOS SSH](../../.agents/skills/pectin-macos-ssh/SKILL.md) | Use the installed account and macOS host key once Remote Login responds. |
| Check actual HDMI output, keyboard, mouse or virtual media remotely | [Comet](../../.agents/skills/pectin-comet/SKILL.md) | Network the KVM separately. HDMI carries video and USB carries input and media. |
| Recover a hung Pi | Debug Probe and a Pi-only reset | Save the trace. With no remote power control, arrange a manual power cycle and verify Linux on UART. |

Use any reachable Pi interface. Configure networking separately in recovery and macOS. A KVM is optional for
remote video and input. SSH and kernel trials only need a route to the Pi. Leave the probe connected across resets.

## Recovery components

| Component | Runs on | Responsibility |
| --- | --- | --- |
| [pctl](src/main.rs) | macOS or Linux | Capture UART, hash the local image and send commands and data over SSH. |
| [prepare.py](prepare.py) | Mac, once per card | Assemble the Linux kernel, initramfs and boot settings. |
| [init](recovery/init) and [lease](recovery/lease) | Pi in recovery | Start networking and SSH, then print each interface's address on UART. |
| [pctl-recovery](recovery/pctl-recovery) | Pi in recovery | Verify and select the kernel, unmount BOOT and request a trial boot. |

## Prepare the files on the Mac

Build and check the CLI locally. Keep private images, keys and logs out of Bazel and shared caches.

```sh
bazel build //crates/tools-lab:pctl
bazel test //crates/tools-lab:tests
```

Start with a working [Pectin SD installation](../../tools/prepare/README.md) on a dedicated test card. Identify the
removable SD card and its BOOT partition with `diskutil list` and `diskutil info`. Verify the device, UUID,
size and partition layout. This configuration expects partition 2 on the built-in SD reader on the Pi.
Mount that partition, using administrator privileges if needed. Back up its boot files to a private directory
and check the backup against the card. Keep it for restoring the normal boot path.

Use Python 3.11 or newer, Clang, LLVM's `ld.lld`, macOS bsdtar and OpenSSH. Download the
[Alpine Raspberry Pi 3.25.1 aarch64 archive](https://dl-cdn.alpinelinux.org/alpine/v3.25/releases/aarch64/alpine-rpi-3.25.1-aarch64.tar.gz)
locally. The builder checks its [published SHA-256](https://dl-cdn.alpinelinux.org/alpine/v3.25/releases/aarch64/alpine-rpi-3.25.1-aarch64.tar.gz.sha256)
and compares the Pi 5 device trees and stepping overlay with the backed-up Pectin files. Review any mismatch
before proceeding. The archive supplies Linux, the packet socket module, BusyBox, musl, OpenSSH, libcrypto and zlib.
They retain their upstream licenses. This local build does not grant redistribution rights.

```sh
python3 crates/tools-lab/prepare.py build/lab/alpine-rpi-3.25.1-aarch64.tar.gz \
  build/lab/original ~/.ssh/id_ed25519.pub build/lab/stage
```

Use a new output directory. Each build creates a unique host identity inside the initramfs and a matching
`known_hosts` file on the Mac. Only the public half of the operator's key goes into the image.
The SSH server runs as root and restricts the key to [four commands](recovery/pctl-recovery), with no shell or forwarding.

## Optional recovery Wi-Fi

For a Pi 5 Model B on WPA2-Personal or a mixed WPA2/WPA3 network accepting WPA2, add `--wifi-country US` to the
preparation command above. Substitute the two-letter country code for the radio's location. Omit the flag for
Ethernet only. The Mac needs `7zz` from 7-Zip on PATH for wireless builds. The verified Alpine archive supplies
the Linux modules, Pi 5 firmware, regulatory database, driver options, `wpa_supplicant` and its libraries.
These files retain their original licenses and stay in the private recovery image.

Enter the exact network name and passphrase at the hidden terminal prompts. Use a dedicated network that allows
the controller to reach the Pi. The builder stores the network name and a reusable WPA2 key inside the initramfs.
Anyone with the SD card or image can recover the key. Keep the image, backups and SSH host keys private.
The recovery system does not read macOS settings or mount APFS.

For a matching wired installation, compare the new kernel, boot configuration, command lines, startup stub and
original kernel against the installed files. If unchanged, back up the original recovery archive and its Mac-side
`known_hosts` together. With the card on the Mac, stage the new `recovery/initramfs.gz` under a temporary name on
BOOT, verify its digest, then replace just that archive. Verify after remount and eject. Preserve the current
`tryboot.txt` and both trial kernels. Use the new build's `known_hosts` with the new archive.

Look for `Recovery Wi-Fi starting` and then `Pectin recovery address <ip> (wlan0)` on UART. A wired lease is
labeled `(eth0)`. Verify `pctl status` using the chosen address before deploying. Each link runs DHCP independently
and requests a fresh lease when carrier returns. Provisioning a different network requires rebuilding the private image.

## Install once

Check that BOOT has room for the recovery files and two additional test kernels. Stop if any new names already
exist. With the Pi powered off, copy the staged `recovery/`, `pctl-stub.bin`, `pctl-original.txt` and
`tryboot.txt` to BOOT. Verify the copies. Save the installed `config.txt` as `pctl-backup.txt`, then replace
`config.txt` with the staged one. Verify `pctl-stub.bin` matches `armstub8-2712.bin` before moving the latter
off BOOT. The firmware otherwise loads Pectin's custom startup code for Linux too. Keep the original
`kernel_2712.img`, device trees, overlays and `cmdline.txt` in place. Verify the final files and eject the card.

The [firmware boot configuration](https://www.raspberrypi.com/documentation/computers/config_txt.html) loads
Linux by default. Pectin's [one-time boot](https://www.raspberrypi.com/documentation/computers/raspberry-pi.html#tryboot)
uses the saved settings, explicit startup stub and existing macOS root identifier. The [reboot helper](recovery/tryboot.S)
uses Linux's [RESTART2 interface](https://github.com/torvalds/linux/blob/master/include/uapi/linux/reboot.h)
and [arm64 syscall numbering](https://github.com/torvalds/linux/blob/master/include/uapi/asm-generic/unistd.h)
to pass the firmware command after unmounting BOOT.

## Run a trial

Set `PI` to the recovery address printed on UART. The Comet's address belongs to the KVM. It can provide HDMI and input
independently. On the controller, use the SSH identity authorized during card preparation and the matching
`known_hosts` file from that build. Set the paths below to the controller's copies of the pin file and kernel.

```sh
export PCTL_KNOWN_HOSTS="$PWD/build/lab/stage/known_hosts"
bazel-bin/crates/tools-lab/pctl status "$PI"
bazel-bin/crates/tools-lab/pctl deploy "$PI" build/output/BOOT/kernel_2712.img
bazel-bin/crates/tools-lab/pctl boot "$PI"
```

Status reads the boot files and checks the selected image. Deploy writes the inactive slot, remounts it for
SHA-256 and arm64 header checks and updates only the one-time selection. The limit is 256 MiB per kernel.
Use a kernel compatible with the installed system, drivers and firmware. Updating signed user-space components
requires the [runtime update procedure](../../docs/runtime.md#updating-an-existing-installation).

Boot requests one reboot. Validate the result on UART. On a hang, power-cycle only the Pi. After recovery returns,
`pctl rollback "$PI"` selects the original kernel for the next `pctl boot`. The original may itself have bugs.
To remove recovery, restore the original stub and configuration from the verified backup with the card on the Mac.
