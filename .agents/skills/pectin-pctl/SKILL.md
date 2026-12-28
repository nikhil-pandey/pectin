---
name: pectin-pctl
description: >-
  Run a Pectin kernel trial on a recovery-equipped Raspberry Pi 5 using pctl. Check recovery SSH, deploy a
  compatible kernel, verify a one-time boot on UART, and confirm recovery or select the original kernel.
---

# Run a single Pectin trial

Use the [lab guide](../../../crates/tools-lab/README.md) for provisioning and the
[controller CLI](../../../crates/tools-lab/src/cli.rs) and [Pi command handler](../../../crates/tools-lab/recovery/pctl-recovery)
for the current interface. A prepared card boots Linux in RAM by default. The restricted SSH service accepts
four commands. It provides no interactive shell or general file upload. The controller handles `uart`, `logs`,
`mark` and `hosts` locally. `hosts --refresh` makes SSH checks. Keep lab work local and off shared caches.

[Choose a lab connection](../../../crates/tools-lab/README.md#choose-a-lab-connection) to identify the active OS.
If the Pi is already running macOS, use [macOS SSH](../pectin-macos-ssh/SKILL.md) for live tests. Returning to
recovery interrupts that session. A shared IP address does not imply a shared SSH host key.

Use `pctl hosts` to list saved Pis and `pctl hosts show NAME` to check their settings. For a saved Pi,
`pctl status NAME` identifies the running system. Confirm **Linux recovery** before deploying. A saved
name uses the card key enrolled during setup. The direct address workflow below uses `PCTL_KNOWN_HOSTS`.

## Check readiness without writing

1. Reuse [Debug Probe capture](../pectin-debug-probe/SKILL.md) or start a reader if idle. Check the **current**
   boot. A recovery address followed by a trial and panic belongs to an earlier boot. For a read-only check,
   report the panic and stop. Once a fresh Linux boot reports `Pectin recovery address`, set `PI` to that lease.
   Use the LAN or an existing route to the Pi. On [Wi-Fi builds](../../../crates/tools-lab/README.md#optional-recovery-wi-fi),
   `(wlan0)` identifies wireless DHCP and `(eth0)` identifies wired DHCP. Use the Pi's address or a matching
   recovery alias without `user@`. pctl supplies the recovery account. The KVM has a separate address.
2. Use the SSH identity authorized during
   [card preparation on a Mac](../../../crates/tools-lab/README.md#prepare-the-files-on-the-mac).
   For a Linux controller, the Mac needs that account's Ed25519 public key. The private key stays on the controller.
   Locate the controller's copy of the `known_hosts` file from **this card's build**. Verify the `pctl-recovery`
   alias and export `PCTL_KNOWN_HOSTS` with the matching absolute path. Each new image has a different host key.
   Stop on a mismatch and confirm the OS, host, identity and key before retrying. Keep strict verification enabled.
3. Run from the checkout root on the [Mac or Linux controller](../../../crates/tools-lab/README.md#set-up-the-controller).
   Use the same account for capture and trials, with the same `XDG_STATE_HOME`. Build locally without
   remote caching or build events. Check the revision and help if reusing a binary.

```sh
bazel build //crates/tools-lab:pctl
PCTL=bazel-bin/crates/tools-lab/pctl
"$PCTL" status "$PI"
```

Status mounts BOOT read-only, verifies the original boot files and selected kernel, then reports free space.
On a prepared card, editing `config.txt` or `cmdline.txt` breaks recovery's boot file checks.
A successful check confirms Linux is running. The selected slot is the **next trial target**. For a status
request, stop here.

## Stage, boot and observe

Keep [one UART capture](../pectin-debug-probe/SKILL.md) running across the trial. With pctl capture,
`"$PCTL" logs -f` shows incoming UART alongside recovery commands. Record manual actions with
`"$PCTL" mark "Connected USB SSD"`. For a recent excerpt use `"$PCTL" logs --since 5m`.

Only proceed with the requested actions. A deployment writes the inactive trial slot. A boot interrupts the Pi.
For a visual check, use a local display or an optional [Comet KVM](../pectin-comet/SKILL.md) before rebooting.

1. Record the revision, local changes, OS build, board and RAM. Check the artifact against its build manifest and
   the installed runtime. Set `IMAGE` to the verified `BOOT/kernel_2712.img`. A logo-only change at `2685fa3`
   needed just this file. Check [runtime compatibility](../../../docs/runtime.md#updating-an-existing-installation)
   for other changes. Recovery leaves APFS and signed user-space components alone.
2. Run `"$PCTL" deploy "$PI" "$IMAGE"`. The Pi alternates between `pctl-a.img` and `pctl-b.img`, limits the
   transfer to 256 MiB, remounts BOOT, checks SHA-256 and the arm64 header, then changes `tryboot.txt`.
   Check the reported filename and rerun status. On failure, stop and establish the selected slot before retrying.
3. For an authorized trial, run `"$PCTL" boot "$PI"` once. A successful SSH exit means the reboot was requested.
   Confirm a fresh firmware `TRYBOOT`, the expected image read, Pectin entry and Darwin on UART.
   If the connection drops, check UART before issuing any further command.
4. On a panic, preserve the complete trace. After an authorized Pi-only power cycle, confirm a new default
   Linux boot, fresh DHCP lease and successful status. Update `PI` if the lease changed. Leave recovery ready.
   On macOS, verify the OS build and root disk over [SSH](../pectin-macos-ssh/SKILL.md) before running probes.

## Distinguish recovery from rollback

On a 4 GB Pi 5, a manual power cycle after a Darwin panic restored Linux and verified status. A subsequent
[corrected kernel](../../../docs/issues/fixed/059-usb-capability-read.md) reached macOS login and SSH from the same
card. Verify the startup logo separately on HDMI.

The firmware consumes the one-time request. A hard hang still needs a reset. Returning to Linux retains the selected
trial image. When explicitly requested, `"$PCTL" rollback "$PI"` selects the original `kernel_2712.img` for a future
trial. Check status afterwards. Rollback was exercised in QEMU. It neither reboots nor guarantees a working kernel.
