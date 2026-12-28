# P063 · UART capture could stall when a serial port name was reused

[Tracker](../README.md) / [Fixed](README.md) · UART · Lab tools · Seen at `e9e3ab8` · Fixed in `fe060d2`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Pending |

The [UART reader](../../../crates/tools-lab/src/uart.rs) treats an empty read as 100 ms of silence.
After a disconnect, the old file descriptor can also return zero bytes. If another device already occupied
the same path, `receive` could keep retrying the old descriptor and never reach the USB serial number check.

The reader now compares the device and inode of the open file with the current path. It also treats two
empty reads within one timeout interval as a hangup. On reconnect, it checks for a unique match to the
original USB serial number before and after opening the port. If the port disappears again, it retries.

On December 27, 2026, 18 isolated scenarios passed on Apple silicon running macOS 27.3 (26C62).
With pseudo-terminals and simulated probe discovery, the reader flushed partial lines, detected hangups
with the device node still present and handled path reuse during reconnection. It reported permission,
competing reader and configuration errors when the same probe still owned the port. Physical probes and
the Linux controller remain unverified.

## Next check

On both macOS and Linux controllers, [capture a boot](../../../crates/tools-lab/README.md#choose-the-reader).
Leave the line idle, then unplug the Debug Probe and reuse its port name with a second probe. Check that
silence causes no disconnect, no data comes from the second probe and capture resumes when the original
probe returns with its unique serial number.
