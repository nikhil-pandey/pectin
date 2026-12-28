---
name: pectin-debug-probe
description: >-
  Capture Raspberry Pi 5 UART with a Raspberry Pi Debug Probe on macOS. Use for silent boots, recovery IP discovery,
  one-time boot verification, or Pectin panic triage before SSH is available.
---

# Follow a Pi boot on UART

[Choose a lab connection](../../../crates/tools-lab/README.md#choose-a-lab-connection) before starting a capture. This setup
uses receive-only UART for logs. Use [macOS SSH](../pectin-macos-ssh/SKILL.md) for commands after startup and
an optional [Comet KVM](../pectin-comet/SKILL.md) for remote video and input.

## Attach one reader

Connect the [Debug Probe](https://www.raspberrypi.com/documentation/microcontrollers/debug-probe.html) to the Mac
over USB. With Pi power off, connect the probe's **U** port to the Pi 5 dedicated three-pin debug UART (UART10).
The **D** port is SWD. Leave the Mac and probe powered across Pi resets. UART works independently of networking and HDMI.

On the Mac, identify the probe using `system_profiler SPUSBDataType` and `ls /dev/cu.usbmodem*`. The device suffix
may change. If several devices match, confirm the mapping before opening one. Set `PORT` to the confirmed callout
device and run `lsof "$PORT"`. A second reader can consume bytes from the first.

- If another process is listening, reuse its log or terminal output. Leave the listener running. For an existing
  Rex capture, inspect the relevant layout once and use explicit identifiers from that session. A read-only example
  is `rex capture -s "$SESSION" -b "$BLOCK" --trim --unwrap | tail -n 80`. Keep other panes and focus intact.
- If the port is idle, start a receive-only listener **before** boot. Run from the repository root in a long-lived
  shell. This example uses 115200 baud, 8N1 and no flow control.

```sh
mkdir -p build/lab
log=$(mktemp build/lab/uart.XXXXXXXX)
printf 'UART log %s\n' "$log"
(stty raw 115200 cs8 -parenb -cstopb -ixon -ixoff -crtscts -echo && cat -u) < "$PORT" > "$log"
```

Follow the private file with `tail -f "$log"` in a trusted terminal when live viewing is needed. Extract only
the relevant, sanitized milestones for a shared report.

## Establish which boot produced the evidence

Record the current end of the log before the trial. Read forward from the new reset or firmware banner.
A single scrollback may contain a good Linux lease, a Darwin panic and another Linux boot. Avoid interpreting
the last match for any one string without the intervening boot boundaries.

| Fresh evidence | Interpretation |
| --- | --- |
| Firmware loads `recovery/linux.img` and `recovery/initramfs.gz` | Default recovery selected. Wait for Linux userspace. |
| `Pectin recovery address` | Confirm the current lease with [pctl](../pectin-pctl/SKILL.md) status. Wi-Fi builds label wireless `wlan0` and wired `eth0`. |
| `TRYBOOT`, `tryboot.txt`, `pctl-stub.bin` and the requested image | Firmware selected the trial. Record the filename and bytes read. |
| Pectin enters EL2, EL1, then Darwin | Kernel entry succeeded. Check root mount, login and probes separately. |
| BSD root, APFS mount and launchd | Check Remote Login with the macOS identity. Verify display and USB input separately. |
| `[pectin:thermal]` | Record the temperature and clock limits. Compare with [live cooling readings](../../../docs/cooling.md#monitoring-and-manual-boosts). |
| `panic(cpu` | Capture through the backtrace and end of the panic report before requesting a reset. |

For a silent UART, verify the listener, probe port, cable and boot profile. Check [Pectin UART settings](../../../docs/uart.md).
For verbose Pectin logs keep `console=serial0,115200`, omit `quiet` and `-v`, and preserve the root PARTUUID.
On a recovery card, `config.txt` starts Linux and `tryboot.txt` selects Pectin. Recovery verifies boot file hashes.
Avoid editing a provisioned card during diagnosis.

Report the revision, board and RAM, OS build, boot source, last successful stage, PC, LR, ESR, FAR and relevant
frames. Use matching symbols and account for the kernel slide. Compare a suspected USB panic with
[P059](../../../docs/issues/fixed/059-usb-capability-read.md). A handoff message saying both controllers
are ready preceded the original panic. Check Apple's port startup and BSD root before declaring progress.
Keep raw logs local.
Redact serial numbers, addresses, identifiers and keys from shared excerpts.
