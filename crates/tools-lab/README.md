# Testing one kernel at a time with pctl

Use a dedicated Pi 5, wired Ethernet with DHCP, a Debug Probe on the debug UART at 115200 baud, and a Mac on
the same network. The [Rust CLI](src/main.rs) controls a Linux recovery image in RAM.
It stages Pectin kernels on the SD card's FAT partition. Linux never mounts APFS. Keep the card, recovery
archive and SSH host key private. This is an experimental lab setup for a trusted network.

## Choose a lab connection

| Task | Use | What to check |
| --- | --- | --- |
| Identify the running OS, capture a panic or find the recovery address | [Debug Probe](../../.agents/skills/pectin-debug-probe/SKILL.md) | Read UART from the latest reset. It works before networking and through a crash. |
| Check the card, stage a kernel or request one boot | [pctl](../../.agents/skills/pectin-pctl/SKILL.md) | Use the restricted Linux recovery service on the Pi over Ethernet. |
| Inspect drivers, copy probes or run hardware tests | [macOS SSH](../../.agents/skills/pectin-macos-ssh/SKILL.md) | Use the installed account and macOS host key once Remote Login responds. |
| Check actual HDMI output, keyboard, mouse or virtual media remotely | [Comet](../../.agents/skills/pectin-comet/SKILL.md) | Network the KVM separately. HDMI carries video and USB carries input and media. |
| Recover a hung Pi | Debug Probe and a Pi-only reset | Save the trace. With no remote power control, arrange a manual power cycle and verify Linux on UART. |

With one Ethernet cable, keep it on the Pi for kernel trials and SSH. The Comet can stay offline for these.
For simultaneous remote video and SSH, network both devices. A Tailscale connection to the Comet alone
reaches only the KVM. Leave the probe connected to the Mac across reboots.

## Recovery components

| Component | Runs on | Responsibility |
| --- | --- | --- |
| [pctl](src/main.rs) | Mac | Hash the local image and send commands and data over SSH. |
| [prepare.py](prepare.py) | Mac, once per card | Assemble the Linux kernel, initramfs and boot settings. |
| [init](recovery/init) and [lease](recovery/lease) | Pi in recovery | Start Ethernet and SSH, then print the address on UART. |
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
independently. A Mac outside the LAN needs a route to the Pi.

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
