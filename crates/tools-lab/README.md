# Follow a boot, monitor macOS and test kernels with pctl

Run [pctl](src/cli.rs) on the **controller**, a Mac or Linux computer. The **Pi** is the machine you're
watching or testing.

```text
Controller (Mac or Linux)                         Raspberry Pi
  pctl logs -f        ← USB Debug Probe ← UART    any boot, even offline
  pctl status         → SSH                       macOS or Linux recovery
  pctl monitor        → SSH                       macOS with Remote Login
  pctl deploy         → SSH                       Linux recovery
```

- [Save a Pi](#save-a-pi) with `pctl init`. One name can cover both macOS and recovery.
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
Run `pctl` for the command list or `pctl help monitor` for setup and examples. Use `pctl doctor --local` to check
this computer without connecting to a Pi. For UART alone, go straight to [Follow a boot](#follow-a-boot).

### Save a Pi

For macOS, enable Remote Login, authorize your SSH key and
[verify the Pi's host key](../../.agents/skills/pectin-macos-ssh/SKILL.md#identify-the-os-and-host).
For Linux recovery, have the [current address and this card's trusted `known_hosts`](#check-the-recovery-card) ready.

Run `pctl init` and choose **1 · Connect an existing Pi** to save a new Pi under a short name such as `bench`.
For a Pi you've already saved, choose **3 · Manage saved devices** and pick its name. The number in parentheses
counts saved devices, including offline Pis. It doesn't change the menu numbering.
Each connection is optional. Save a name alone and resume later with `pctl init bench` or `pctl hosts edit bench`.

- **macOS** offers Bonjour, saved SSH aliases and manual addresses. For Bonjour or a manual address,
  enter the Pi’s macOS username separately. Choose a pctl key, your usual SSH settings or a key file.
  An existing private SSH configuration stays with its saved Pi.
- **Linux recovery** needs the trusted `known_hosts` from card preparation. Compare the displayed fingerprint,
  then choose the controller key authorized for that card. Keep the address blank until recovery boots.
  Use `pctl logs -f` before booting and reopen setup to choose a recorded Ethernet or Wi-Fi address.
  The journal can include other Pis and old leases. Verify the current boot before selecting an address.
- **Debug Probe** lets you select a connected probe by number. The saved USB serial follows port changes.
  Listing and pairing leave the existing UART reader alone.

**Saved** means the controller remembers the connection. **Unsaved** marks a pending edit, **Not set** is
optional and **Partial** means a recovery card still needs an address. Choose **Save and finish** for offline
setup or **Save and check status over SSH** to connect.
The latter saves the entry before checking it. Discarding edits leaves any controller key you created in place.

```sh
pctl init
pctl hosts
pctl init bench
pctl status bench
```

With one saved Pi, omit the name from `pctl status`, `pctl doctor`, `pctl monitor` and `pctl ssh`.
In a terminal, `pctl status` shows which SSH destination it is checking. Each address gets two seconds to connect.
The full check allows eight seconds for macOS and 30 seconds for recovery, which verifies boot images on the card.
If SSH is unreachable, follow the Debug Probe with `pctl logs -f` to check for boot progress or a panic.
When status shows macOS, try `pctl monitor bench` for live measurements or `pctl ssh bench` for a shell.
When it shows Linux recovery, check the selected kernel and free BOOT space before a [trial](#run-a-trial).

To add a macOS Pi without the wizard, use `pctl hosts add bench --macos alex@pi.local` with your login and address.
Saved names are case-insensitive and take precedence over matching SSH aliases.
To [add recovery or change a lease](#check-the-recovery-card), use `--update`. It changes only the supplied
settings and clears the last observation when the entry changes.

| Command | What it checks or changes |
| --- | --- |
| `pctl hosts` · `pctl hosts show bench` | List saved Pis or inspect one entry and its last verified observation offline. |
| `pctl hosts edit bench` | Open the connection settings for a saved Pi. |
| `pctl hosts --refresh` | Contact saved Pis. Failed checks retain the previous observation and give a nonzero exit status. |
| `pctl hosts --ssh` | List [OpenSSH aliases](#find-an-ssh-alias), which can include unrelated hosts. |
| `pctl discover` | List probes, SSH aliases and recovery addresses from the last recorded boot. |
| `pctl discover --bonjour` | Also list local SSH advertisements. These can include unrelated computers. |
| `pctl doctor bench` | Check controller tools, device settings and access to the Pi. |
| `pctl hosts remove bench` | Forget the entry and its last observation. The Pi and key files stay unchanged. |

### SSH keys and local files

Choose the pctl-managed key in the wizard or use `pctl init --key-only` to create or reuse a controller Ed25519 key.
Share only the displayed `.pub` file. Authorize it for the macOS account or use it when
[preparing recovery](#prepare-the-files-on-the-mac). If you set a passphrase, run the displayed `ssh-add` command
before using pctl. For `pctl hosts add`, use `--generate-key` for that key or `--identity FILE` for an existing key.
A saved `-F FILE` controls macOS SSH settings, including `IdentityFile`. In that case the separate identity applies
only to recovery. The wizard can save an independent recovery identity. An explicit `--identity` or
`--generate-key` on update restores the shared key selection.

The two systems have **separate host keys**, even at the same IP. [Status](src/inspect.rs) checks only the saved
destinations. If both are configured, it checks macOS first. If SSH cannot reach macOS or verify its host key,
pctl can check recovery with the card's own key. A denied login stops the check. Confirm the OS, address, account
and keys before retrying.

Run `pctl config` to see the paths for this controller account. Keep the same account and
[XDG settings](https://specifications.freedesktop.org/basedir/latest/) in each pane. On either platform, an
absolute XDG path overrides the corresponding default and pctl appends `pectin/`. If you already set
`XDG_STATE_HOME` on macOS, earlier logs stay in `~/Library/Logs/Pectin/`. To read them, run
`env -u XDG_STATE_HOME pctl logs`.

| Files | macOS default | Linux default | Override |
| --- | --- | --- | --- |
| `devices.toml` | `~/Library/Application Support/Pectin/` | `~/.config/pectin/` | `XDG_CONFIG_HOME` |
| Managed key pair in `ssh/` | `~/Library/Application Support/Pectin/` | `~/.local/share/pectin/` | `XDG_DATA_HOME` |
| `last_seen.toml` and [journal](#read-the-journal) | `~/Library/Logs/Pectin/` | `~/.local/state/pectin/` | `XDG_STATE_HOME` |

## Use a Linux controller

For UART, install `lsof` and GNU `stty`. Monitoring and recovery commands need the OpenSSH client.
Deployment also uses GNU `sha256sum`. On Debian and Ubuntu the runtime packages are `lsof`, `coreutils`
and `openssh-client`. Optional Bonjour discovery uses `avahi-browse` from `avahi-utils` and a running Avahi
daemon. macOS includes `dns-sd`. Both browse SSH advertisements for up to three seconds without signing in.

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
- `pctl uart list` shows ports, readers and available probe serials. If another program owns the port, use its output.
  Opening a second reader during capture can split the data. To switch from `cat`, stop it between trials
  and start `pctl logs -f` again.
- With several probes, run `pctl uart capture PORT` using the listed device path. To select a probe by serial,
  save it with `pctl hosts add bench --update --probe SERIAL` and run `pctl uart capture bench`.
  Capture runs in the foreground. Use `pctl logs -f` in a separate pane to view the log.
- To keep recording across SSH disconnects, run `pctl uart capture` in a persistent terminal on the controller
  and use `pctl logs -f` when you reconnect.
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

The [private journal](#ssh-keys-and-local-files) keeps `events.jsonl` and one previous file,
`events.1.jsonl`, up to 8 MiB each. Save relevant evidence before it rotates. Keep raw output local.
`--json` prints one event per line with Unix milliseconds (`time_ms`), source, kind and message.
UART messages retain their line endings. Partial output is recorded after 100 ms of silence or at 16 KiB.
For invalid UTF-8, `raw_hex` preserves the original bytes.

## Monitor macOS on the Pi

On the Pi, enable Remote Login for your macOS account. Set up key-based access from the controller and
[verify the macOS host key](../../.agents/skills/pectin-macos-ssh/SKILL.md#identify-the-os-and-host) before connecting.
pctl uses OpenSSH in batch mode with strict host verification. Linux recovery has its own account and host key,
even when both systems use the same IP address.

On the controller, use `pctl monitor bench` for a [saved Pi](#save-a-pi). To connect directly, use
`pctl monitor alex@pi.local` or `pctl monitor alex@192.0.2.15 --duration 30s`.
Replace `alex` and the address with the login and hostname or IP you use for macOS. You can omit `user@`
when SSH already selects the correct account.

### Find an SSH alias

Run `pctl hosts --ssh` to list literal `Host` names in `~/.ssh/config`. It follows common `Include` paths such as
`config.d/*.conf` and skips wildcard host patterns. It reads local files without contacting hosts, checking
keys or identifying the running OS. For a separate configuration, use `pctl hosts --ssh -F "./Lab files/config"`.
Passing `-F` to `pctl monitor` selects a direct SSH destination. To save the configuration with a Pi, use
`pctl hosts add bench --macos pi-macos -F "./Lab files/config"`.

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
`pctl logs --source metrics --json`. The private log includes the saved name or SSH host, PIDs and short macOS accounting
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

[Build pctl](#set-up-the-controller) on the preparation Mac and on the controller if they differ.
Check the controller build with `bazel test //crates/tools-lab:tests`. Keep private images, keys and logs
out of Bazel and shared caches.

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

From the checkout root on the Mac, run **`pctl prepare`** or choose the recovery option in `pctl init`.
Choose an existing Pi to keep its macOS and probe settings or name a new Pi. Supply the archive,
verified BOOT backup directory, a new private output directory and an optional
[Wi-Fi country code](#optional-recovery-wi-fi). Choose the SSH key for the **controller account**.

- If this Mac is the controller, choose its managed key or select the option to enter a local
  Ed25519 private key with a matching `.pub` file.
- For a Linux controller or another Mac, run `pctl init --key-only` there or use an existing Ed25519 key.
  Bring only the `.pub` file to the preparation Mac and supply its path.

The wizard stages files and saves the Pi and recovery fingerprint on the Mac. The SD card stays unchanged
until [installation](#install-once). After the first recovery boot, run `pctl init bench` and select the recorded address.
For manual staging, run the [builder](prepare.py) directly with the controller's public key.

```sh
python3 crates/tools-lab/prepare.py build/lab/alpine-rpi-3.25.1-aarch64.tar.gz \
  build/lab/original ~/.ssh/id_ed25519.pub build/lab/stage
```

Each build creates a unique host identity inside the initramfs and a matching `known_hosts` file on the Mac.
Transfer that file to the controller over a trusted channel and keep it with this card's records.
It pins the card's public host key under `pctl-recovery`. Only the public half of the operator's key goes into the image.
The SSH server runs as root and restricts the key to [four commands](recovery/pctl-recovery), with no shell or forwarding.

## Optional recovery Wi-Fi

For a Pi 5 Model B on WPA2-Personal or a mixed WPA2/WPA3 network accepting WPA2, enter the two-letter country
code for the radio's location when `pctl prepare` asks, or pass `--wifi-country US` to `prepare.py` for the US.
Press Enter in the wizard or omit the flag for Ethernet only.
The Mac needs `7zz` from 7-Zip on PATH for wireless builds. The verified Alpine archive supplies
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

If `pctl prepare` saved `bench` on this controller, set or update its lease and check the result.

```sh
PI=bench
pctl hosts add "$PI" --update --recovery 192.0.2.42
pctl status "$PI"
```

For a card prepared elsewhere, transfer `known_hosts` over a trusted channel to the controller.
Include `--update` if the name already exists. If the card uses this controller's managed key, replace
`--identity ~/.ssh/id_ed25519` with `--generate-key`.

```sh
PI=bench
pctl hosts add "$PI" --recovery 192.0.2.42 --known-hosts ./known_hosts --identity ~/.ssh/id_ed25519
```

Compare the displayed fingerprint with the preparation Mac's output before running `pctl status "$PI"`.
After rebuilding a card, use `pctl hosts add bench --update --known-hosts FILE` in a terminal. Verify the
new fingerprint independently before typing `REPLACE`. A changed file alone cannot replace the enrolled key.
For manual builds, run `ssh-keygen -l -E sha256 -f known_hosts` in the Mac's output directory.
Keep the controller's file in place. Named recovery commands check it against the saved fingerprint.
After rebuilding, verify the new key independently before `pctl hosts add "$PI" --update --known-hosts FILE`.

### Use a direct recovery address

An explicit IP checks Linux recovery only. For this workflow, set `PCTL_KNOWN_HOSTS` in the same shell
as the recovery commands. A saved Pi uses its own card file.

```sh
PI=192.0.2.42
export PCTL_KNOWN_HOSTS="$PWD/build/lab/stage/known_hosts"
pctl status "$PI"
```

Status reads the boot files and checks the image selected for the next trial. Piping direct recovery commands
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

[Check the card](#check-the-recovery-card) first and confirm that status shows Linux recovery. Keep `PI` set to
the saved name or direct recovery address. Use a local kernel compatible with the installed system,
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

The [controller library](src/lib.rs) exposes [saved devices](src/inventory.rs), [OS checks](src/inspect.rs),
UART capture, journal events, recovery operations and typed [performance samples](src/monitor.rs).
The CLI owns argument parsing, filters and terminal output.
A future gRPC service can call the same Rust code directly.
Keep one owner for each physical capture. Let clients subscribe without opening another reader.
Keep raw UART and video streams separate from the event log and correlate them by source and time.
The current CLI runs locally and needs no server.
