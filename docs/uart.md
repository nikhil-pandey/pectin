# UART debugging

> [!IMPORTANT]
> **Using a [pctl recovery card](../crates/tools-lab/README.md#prepare-the-files-on-the-mac)?** Skip the BOOT edits below.
> Linux recovery verifies `config.txt` and `cmdline.txt` against hashes recorded during card preparation.
> Editing either breaks recovery checks. [Start the reader](#start-the-reader) with the installed settings.

**For a full macOS kernel log, remove `quiet` from the default `BOOT/cmdline.txt` and omit `-v`.** No rebuild is needed.

For [boot messages on HDMI](runtime.md#verbose-startup-on-hdmi), keep `quiet` and add `-v` instead.

## Capture a boot log

1. [Mount BOOT](runtime.md#maintaining-the-boot-volume) on the Pi or, if it won’t start, on another Mac.
2. Edit `cmdline.txt` on one line. **Keep `root=PARTUUID=…` unchanged.** For early [firmware logs](https://www.raspberrypi.com/documentation/computers/config_txt.html#uart_2ndstage), set `uart_2ndstage=1` in `config.txt`.
3. Use the dedicated UART10 debug connector. If it’s inaccessible, [select the 40-pin header](#use-the-40-pin-header) in `config.txt` before unmounting.
4. **Unmount BOOT.** With the Pi off, reconnect the drive if needed.

## Start the reader

With the Pi off, attach a [Debug Probe](https://www.raspberrypi.com/documentation/microcontrollers/debug-probe.html)
to the Pi's debug UART and the receiving computer. On a Mac or Linux computer,
[set up pctl](../crates/tools-lab/README.md#set-up-the-controller) and check `pctl uart list`.
With one idle probe, run `pctl logs -f` and wait for confirmation of live recording
on that port before powering on the Pi. Saved messages can describe an earlier connection.

For UART alone, `pctl logs -f --source uart` can also start capture. For several probes or an existing reader,
[choose the reader](../crates/tools-lab/README.md#choose-the-reader) first. Use only one reader per port.
If you use a separate serial terminal, set it to **115200 baud, 8N1, no flow control** and start recording before boot.

## Choose how much to log

| macOS logs | Serial options in `cmdline.txt` |
| --- | --- |
| Brief startup messages and errors (default) | `console=serial0,115200 quiet` |
| Verbose | `console=serial0,115200` |
| Off | Remove both options |

Verbose logging can slow startup. After debugging, add `quiet` back and set `uart_2ndstage=0` in `config.txt`. Unmount BOOT before restarting.

## Use the 40-pin header

In your board’s section of `config.txt`, uncomment both lines below. On the standard Pi 5, also comment out `dtparam=uart0=on`.

```ini
enable_rp1_uart=1
dtparam=uart0_console=on
```

With power off, connect **pin 6 (GND)** to ground and **pin 8 (GPIO14, TX)** to RX on a 3.3 V adapter. This reserves GPIO14/15 and disables [UART0 for apps](header.md#uart0-for-apps).
