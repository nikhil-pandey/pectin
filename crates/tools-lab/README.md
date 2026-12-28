# Follow a boot, monitor macOS and test kernels with pctl

Run [pctl](src/cli.rs) on the **controller**, a Mac or Linux computer. The **Pi** is the machine you're
watching or testing.

```text
Controller (Mac or Linux)                         Raspberry Pi
  pctl logs -f        ← USB Debug Probe ← UART    any boot, even offline
  pctl monitor        → SSH                       macOS with Remote Login
  pctl status         → SSH                       Linux recovery
```

- [Follow a boot](#follow-a-boot) with a Raspberry Pi Debug Probe. Start recording before powering on the Pi.
- [Monitor macOS](#monitor-macos-on-the-pi) with the SSH login you use for the Pi. You can leave the probe unplugged.
- [Check a recovery card](#check-the-recovery-card) before a [kernel trial](#run-a-trial).
  Only this workflow needs [one-time card preparation on a Mac](#prepare-the-files-on-the-mac).

## Set up the controller

For a remote lab, SSH into the controller first. Build there with Bazel and a C++ toolchain from the checkout root.
The same commands work on both platforms. On Linux, check the [runtime tools and device access](#use-a-linux-controller).

```sh
bazel build //crates/tools-lab:pctl
export PATH="$PWD/bazel-bin/crates/tools-lab:$PATH"
command -v pctl
pctl --version
```

Check that `command -v` points into this checkout. Repeat the `export` from the checkout root in each new shell.
Run `pctl` for the command list, `pctl monitor -h` for a short example or `pctl help monitor` for setup and options.
To check the local journal without a Pi, run `pctl mark "Lab setup"` and then `pctl logs --source mark -n 1`.

Use **the same controller account** in each pane so capture, monitoring, trials and notes share one
[journal](#read-the-journal). On Linux, keep `XDG_STATE_HOME` consistent across SSH sessions too.
To keep recording across SSH disconnects, run `pctl uart capture` in a persistent terminal on the controller
and use `pctl logs -f` when you reconnect.

## Use a Linux controller

For UART, install `lsof` and GNU `stty`. Monitoring and recovery commands need the OpenSSH client.
Deployment also uses GNU `sha256sum`. On Debian and Ubuntu the runtime packages are `lsof`, `coreutils`
and `openssh-client`.

Connect the [Debug Probe](https://www.raspberrypi.com/documentation/microcontrollers/debug-probe.html) to
the controller. Check that your account has access to the listed device, typically `/dev/ttyACM0`. The
[Linux adapter](src/linux.rs) checks the USB parent in [sysfs](https://docs.kernel.org/admin-guide/sysfs-rules.html)
against the [probe's USB IDs](https://github.com/raspberrypi/debugprobe/blob/master/src/usb_descriptors.c).
Other serial devices are ignored.

## Follow a boot

Connect the [Debug Probe](../../.agents/skills/pectin-debug-probe/SKILL.md) to the Pi's debug UART and controller.
On the [controller](#set-up-the-controller), run these commands before powering on the Pi.

```sh
pctl uart list
pctl logs -f
```

With one idle Raspberry Pi Debug Probe, wait for confirmation of live recording on the listed port after the saved
events. A saved connection message only describes a past event. Leave this pane running.
It reads at 115200 baud, 8N1, without flow control. The Pi's [boot settings](../../docs/uart.md) determine how
much it prints. Each `RPi: BOOTSYS` firmware banner starts a new boot in the display.

### Choose the reader

- `pctl logs -f` and `pctl logs -f --source uart` can start recording a single idle probe. Following `mark`,
  `pctl` or `metrics` only reads the journal. Start a separate capture if you need UART while using those filters.
- `pctl uart list` shows ports and readers. If another program owns the port, use its output.
  Opening a second reader during capture can split the data. To switch from `cat`, stop it between trials
  and start `pctl logs -f` again.
- With several probes, run `pctl uart capture PORT` using the listed device path. This records in the
  foreground. Use `pctl logs -f` in a separate pane to view the log.
- Each journal has one UART recorder. Other followers can read the log even while the recorder waits for
  a disconnected probe to return. When available, the USB serial number identifies the same probe.
  Check the port with `pctl uart list`. Ctrl-C in the recording pane stops capture.
  Restart an unfiltered follower to start a new capture.

### Read the journal

The log combines serial output, recovery commands and their results, performance samples and your notes.
It records the recovery handler's fixed error messages. Other SSH diagnostics stay in the terminal.
Try these commands in another pane.

```sh
pctl mark "Connected USB SSD"
pctl logs --since 5m
pctl logs --source uart -n 50
pctl logs --json
```

`pctl logs` shows the last 100 matching events. `--since` shows the whole requested window within the retained log
unless you also supply `-n`. Use `pctl logs -f -n 0` for just new events. The timestamps show when the controller
recorded each event in UTC. Serial buffering adds delay. Use timestamps from the Pi for timing within a boot.

The private log lives in `~/Library/Logs/Pectin/` on macOS. Linux uses
[`$XDG_STATE_HOME/pectin/`](https://specifications.freedesktop.org/basedir/latest/), normally
`~/.local/state/pectin/`. The controller keeps `events.jsonl` and one previous file,
`events.1.jsonl`, up to 8 MiB each. Save relevant evidence before it rotates. Keep raw output local.
`--json` prints one event per line with Unix milliseconds (`time_ms`), source, kind and message.
UART messages retain their line endings. Partial output is recorded after 100 ms of silence or at 16 KiB.
For invalid UTF-8, `raw_hex` preserves the original bytes.

## Monitor macOS on the Pi

On the Pi, enable Remote Login for your macOS account. Set up key-based access from the controller and
[verify the macOS host key](../../.agents/skills/pectin-macos-ssh/SKILL.md#identify-the-os-and-host) before connecting.
pctl uses OpenSSH in batch mode with strict host verification. Linux recovery has its own account and host key,
even when both systems use the same IP address.

On the controller, use `pctl monitor alex@pi.local` or `pctl monitor alex@192.0.2.15 --duration 30s`.
Replace `alex` and the address with the login and hostname or IP you use for macOS. You can omit `user@`
when SSH already selects the correct account.

### Find an SSH alias

Run `pctl hosts` to list literal `Host` names in `~/.ssh/config`. It follows common `Include` paths such as
`config.d/*.conf` and skips wildcard host patterns. It reads local files without contacting hosts, checking
keys or identifying the running OS. For a separate configuration, use `pctl hosts -F "./Lab files/config"`
and pass the same `-F "./Lab files/config"` to `pctl monitor`.

To give the Pi a short name, adapt this entry in the controller's `~/.ssh/config`. Use your actual login,
address, identity and the alias and file under which you verified the macOS host key.

```sshconfig
Host pi-macos
    HostName pi.local
    User alex
    IdentityFile ~/.ssh/id_ed25519
    HostKeyAlias pi-macos
    UserKnownHostsFile ~/.ssh/known_hosts
```

Then run `pctl monitor pi-macos`. For a timed session, the first command below prints JSON and the second
shows the recent measurements from the journal.

```sh
pctl monitor pi-macos --duration 10m --interval 5s --json
pctl logs --source metrics --since 10m
```

### Read the measurements

The [sampler](src/sample.sh) runs stock macOS tools over one SSH session. It installs nothing on the Pi.
The controller records a baseline, then one sample every five seconds until Ctrl-C or the last complete interval
within `--duration`. Choose a duration at least as long as the interval. A terminal shows a live dashboard.
Pipes receive one summary per sample. With `--json`, each line is the same event you can replay with
`pctl logs --source metrics --json`. The private log includes the hostname or alias, PIDs and short macOS accounting
names (`ps -o ucomm`). Long process names may be truncated.

Run `pctl logs -f` alongside the monitor to follow UART and metrics together. Use `pctl mark "Display asleep"`
to label a change. Metrics are timestamped on receipt by the controller. SSH latency and driver refresh periods
limit how precisely you can correlate an individual reading with UART. Monitoring ends if SSH disconnects.
An independent UART capture continues.

- **CPU busy** is the interval average across all cores from `iostat`. The baseline skips its uptime average.
  Process CPU comes from `ps` over its own recent window, with 100% equal to one core.
- **CPU clock** is the measured frequency. CPU states show time added to the governor's residency counters during
  the session. The heading totals the published increments, which can arrive in batches. JSON carries each
  increment separately. GPU busy and clock are the accelerator driver's utilization estimate and reported clock.
- **VDD_CORE** is the latest paired PMIC reading for that rail only. It normally refreshes every 30 seconds.
  A disabled fan port tells you nothing about external cooling. Missing readings appear as `—` or JSON `null`.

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

Build the CLI on the [controller](#set-up-the-controller) and check it there with `bazel test //crates/tools-lab:tests`.
Prepare the card on a Mac. Keep private images, keys and logs out of Bazel and shared caches.

> [!IMPORTANT]
> Choose [UART settings](../../docs/uart.md) before preparing the card. Recovery checks `config.txt` and
> `cmdline.txt` against the hashes recorded during preparation. Editing either file on a prepared card
> causes recovery commands to fail.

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

Use a new output directory and the **controller account's Ed25519 public key**. If the controller is a Linux
server or another Mac, copy just its `.pub` file to the preparation Mac and substitute that path for
`~/.ssh/id_ed25519.pub` below. Leave the private key on the controller.

```sh
python3 crates/tools-lab/prepare.py build/lab/alpine-rpi-3.25.1-aarch64.tar.gz \
  build/lab/original ~/.ssh/id_ed25519.pub build/lab/stage
```

Each build creates a unique host identity inside the initramfs and a matching `known_hosts` file on the Mac.
Transfer that file to the controller over a trusted channel and keep it with this card's records.
It pins the card's public host key under `pctl-recovery`. Only the public half of the operator's key goes into the image.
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

## Check the recovery card

Leave [UART recording](#follow-a-boot) running. Find `Pectin recovery address` in the **current Linux boot**.
For example, `Pectin recovery address 192.0.2.42 (eth0)` gives the wired address `192.0.2.42`.
Ignore older leases. A Comet KVM has its own address for video and input.

In a second pane on the controller, use the SSH identity authorized at preparation and the matching
`known_hosts` file for this card. Replace the example address and file path. pctl supplies the recovery
user, so pass a hostname, IP or recovery alias without `user@`.

```sh
PI=192.0.2.42
export PCTL_KNOWN_HOSTS="$PWD/build/lab/stage/known_hosts"
pctl status "$PI"
```

Status reads the boot files and checks the image selected for the next trial. Piping recovery commands
preserves the handler's original output. Diagnostics go to standard error.

If your key has a custom filename, set `IdentityFile` in the controller's `~/.ssh/config`. For example, adapt
this entry and use `PI=pi-recovery` with the same `PCTL_KNOWN_HOSTS` setting. Update `HostName` when the lease changes.

```sshconfig
Host pi-recovery
    HostName 192.0.2.42
    IdentityFile ~/.ssh/lab_ed25519
```

If verification fails, check the current OS, lease and card build before reconnecting. Keep the macOS and
recovery host keys separate.

## Run a trial

[Check the card](#check-the-recovery-card) first. Use a local kernel compatible with the installed system,
drivers and firmware. Updating signed user-space components requires the
[runtime update procedure](../../docs/runtime.md#updating-an-existing-installation).

1. Stage the kernel with `pctl deploy "$PI" build/output/BOOT/kernel_2712.img`, substituting the image path on
   the controller. Recovery writes the inactive slot, remounts BOOT, checks SHA-256 and the arm64 header,
   then updates the one-time selection. The limit is 256 MiB per kernel. The Pi stays in recovery.
2. Run `pctl status "$PI"` and check which image is selected. If SSH dropped during deployment, check the
   selection before taking further action.
3. With UART recording, run `pctl boot "$PI"` once. Success confirms the restart request. Watch UART for a
   fresh `TRYBOOT`, the expected image and macOS startup. If SSH drops, the outcome is unknown. Check UART
   before retrying.

On a hang, save the trace and power-cycle only the Pi. After recovery returns, check the new lease and status.
`pctl rollback "$PI"` selects the original kernel for the next `pctl boot` and leaves the Pi in recovery.
Check the selection with `pctl status "$PI"`. The original kernel may itself have bugs.
To remove recovery, restore the original stub and configuration from the verified backup with the card on the Mac.

## Design for local and remote clients

The [controller library](src/lib.rs) exposes UART capture, journal events, recovery operations and typed
[performance samples](src/monitor.rs). The CLI owns argument parsing, filters and terminal output.
A future gRPC service can call the same Rust code directly.
Keep one owner for each physical capture. Let clients subscribe without opening another reader.
Keep raw UART and video streams separate from the event log and correlate them by source and time.
The current CLI runs locally and needs no server.
