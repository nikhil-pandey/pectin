---
name: pectin-macos-ssh
description: >-
  Use SSH on a Raspberry Pi running Pectin macOS to check login readiness, inspect live drivers, USB devices
  and cooling, copy probes and run hardware tests. Use pctl for Linux recovery and kernel deployment.
---

# Check a running Pectin installation

[Choose a lab connection](../../../crates/tools-lab/README.md#choose-a-lab-connection) if the boot stage is unclear.

## Identify the OS and host

1. Check [UART](../pectin-debug-probe/SKILL.md) for the latest boot. Darwin, BSD root and launchd are useful
   milestones. Remote Login can start later, especially on first startup. A Linux recovery lease from a previous
   boot is only a candidate. Verify the current interface and address against trusted DHCP records.
   Recovery Wi-Fi settings and leases are independent of macOS Wi-Fi.
2. Use the installed macOS account and its configured SSH identity. The same Pi can reuse an IP address with
   **two different SSH host keys**. Keep the card's `pctl-recovery` pin separate. For macOS, reuse its verified
   host alias and known-hosts file. For first contact, verify the host key through a trusted channel, such as the
   local Pi console. On mismatch or authentication failure, confirm the OS, host, account and key before retrying.
   Keep host records, addresses, credentials and raw output private.
3. For a key-based installation, set `PI`, `PI_USER`, `PI_KEY`, `MACOS_ALIAS` and `MACOS_HOSTS` on the controller.
   Use the alias under which that Pi's macOS host key is pinned. Reuse the options with `scp` for requested transfers.

```sh
options=(-o BatchMode=yes -o IdentitiesOnly=yes -i "$PI_KEY"
         -o StrictHostKeyChecking=yes -o "HostKeyAlias=$MACOS_ALIAS" -o "UserKnownHostsFile=$MACOS_HOSTS")
ssh "${options[@]}" "$PI_USER@$PI" 'sw_vers; uptime; mount | grep " on / "; diskutil info /'
```

## Verify the requested behavior

Run the relevant commands on the Pi. Compare the OS build and startup disk with the intended installation.

- **Performance** — run [`pctl monitor HOST --duration 30s`](../../../crates/tools-lab/README.md#monitor-macos-on-the-pi)
  on the Mac or Linux controller. Use a verified macOS SSH alias, or `user@host` if the direct destination
  already has key-based access and a verified host key. `pctl hosts` lists saved Pis. With one saved Pi, use
  `pctl status` and `pctl monitor` directly. `pctl hosts --ssh` lists literal names from `~/.ssh/config`
  and common includes without contacting hosts. Use the same `-F FILE` on `hosts` and `monitor` for a private config.
  Use the recorder's account and the same `XDG_STATE_HOME`. `pctl logs --since 1m` shows samples
  alongside recorded UART events and notes.
- **Login** — `stat -f %Su /dev/console` identifies the console owner. SSH can work before GUI sign-in.
  Check the actual display locally or through the [Comet](../pectin-comet/SKILL.md) for visual claims.
- **USB** — `ioreg -p IOUSB -w0` distinguishes active controllers from attached devices. For
  [P059](../../../docs/issues/fixed/059-usb-capability-read.md), inspect `ioreg -p IODeviceTree -n pcie -r -d 1 -l -w0`.
  Compare the parent range with the board's live RP1 mapping. Confirm actual input separately from enumeration.
- **Heat** — use the [fan and temperature readings](../../../docs/cooling.md#monitoring-and-manual-boosts).
  Check sensor validity, fan route and UART thermal limits before interpreting benchmark results. A disabled
  fan route indicates that Pectin cannot manage the connector. External cooling may still be present.
- **Hardware probes** — follow the [Pi guide](../../../tests/pi/README.md#run-the-first-five-probes) for the matching
  build. Record the workload, exit status and measured result. Booting alone does not verify a migrated component.

For an authorized restart, follow the [BOOT unmount checks](../../../docs/runtime.md#restarting-a-test-board).
A one-time trial normally returns to Linux on reset. Use [pctl](../pectin-pctl/SKILL.md) after a fresh recovery
lease and verified status. Leave a working macOS session running during read-only checks.
