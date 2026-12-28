---
name: pectin-debug-probe
description: >-
  Capture Raspberry Pi 5 UART with a Raspberry Pi Debug Probe on macOS or Linux. Use for silent boots,
  recovery IP discovery, one-time boot verification, or Pectin panic triage before SSH is available.
---

# Follow a Pi boot on UART

[Choose a lab connection](../../../crates/tools-lab/README.md#choose-a-lab-connection) before starting a capture. This setup
uses receive-only UART for logs. Use [macOS SSH](../pectin-macos-ssh/SKILL.md) for commands after startup and
an optional [Comet KVM](../pectin-comet/SKILL.md) for remote video and input.

## Attach one reader

Connect the [Debug Probe](https://www.raspberrypi.com/documentation/microcontrollers/debug-probe.html) to the controller
over USB. With Pi power off, connect the probe's **U** port to the Pi 5 dedicated three-pin debug UART (UART10).
The **D** port is SWD. Keep the controller and probe powered across resets. UART works without networking or HDMI.

On the [Mac or Linux controller](../../../crates/tools-lab/README.md#set-up-the-controller), check the probes
from the checkout root. Use the same account across panes and the same `XDG_STATE_HOME` so all commands
read the recorder's journal. UART capture works independently of the Pi's OS or recovery configuration.

```sh
bazel build //crates/tools-lab:pctl
PCTL=bazel-bin/crates/tools-lab/pctl
"$PCTL" uart list
```

- If pctl is recording, use `"$PCTL" logs -f` to follow its log. For a snapshot, use `"$PCTL" logs --source uart -n 80`.
- If another program is listening, reuse its log or terminal output. Leave the listener running. For an existing
  Rex capture, inspect the relevant layout once and use explicit identifiers from that session. A read-only example
  is `rex capture -s "$SESSION" -b "$BLOCK" --trim --unwrap | tail -n 80`. Keep other panes and focus intact.
- For one idle probe, start `"$PCTL" logs -f` in a long-lived shell. Wait for live recording on the listed port
  **before** boot. Saved events or another recorder holding the journal lock cannot confirm an attached probe.
  Leave it running across resets. If several probes are present, identify the right one first and run
  `"$PCTL" uart capture "$PORT"` with its current device path. For a saved serial, use `pctl uart capture NAME`.
  A second reader can consume bytes from the first.
- Only unfiltered `logs -f` and `logs -f --source uart` can start capture. Following `mark`, `pctl` or `metrics`
  reads the journal alone. To survive remote shell disconnects, run `uart capture` in a persistent terminal.

## Establish which boot produced the evidence

Record the current end of the log before the trial. Read forward from the new reset or `RPi: BOOTSYS` banner.
Controller timestamps indicate when output arrived. Preserve the Pi's timestamps when comparing stages within a boot.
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

For a silent UART, verify the listener, probe port, cable and boot profile. On a recovery card, `config.txt` starts
Linux and `tryboot.txt` selects Pectin. Leave `config.txt` and `cmdline.txt` intact. Recovery verifies their hashes.
On a standard installation, check [Pectin UART settings](../../../docs/uart.md). For verbose Pectin logs keep
`console=serial0,115200`, omit `quiet` and `-v`, and preserve the root PARTUUID.

Report the revision, board and RAM, OS build, boot source, last successful stage, PC, LR, ESR, FAR and relevant
frames. Use matching symbols and account for the kernel slide. Compare a suspected USB panic with
[P059](../../../docs/issues/fixed/059-usb-capability-read.md). A handoff message saying both controllers
are ready preceded the original panic. Check Apple's port startup and BSD root before declaring progress.
Keep raw logs local.
Redact serial numbers, addresses, identifiers and keys from shared excerpts.
