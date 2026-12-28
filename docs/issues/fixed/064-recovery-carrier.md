# P064 · Recovery could miss a short carrier loss and keep a stale lease

[Tracker](../README.md) / [Fixed](README.md) · Networking · Linux recovery · Seen at `608d59e` · Fixed in `2e8f059`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Pending |

The [recovery network loop](../../../crates/tools-lab/recovery/init) sampled carrier every two seconds while
`udhcpc` was running. If Ethernet or Wi-Fi dropped and returned between samples, both reads could report an
active link. The client could then keep its previous address and route after moving to another network.

The loop now reads each interface’s `carrier_down_count` before starting DHCP. An increased count causes
recovery to stop that client, clear its address and request a fresh lease even if carrier is already back.

On December 27, 2026, QEMU ran Linux `6.18.68-0-rpi` and BusyBox 1.38.0 with two virtual network interfaces.
The original loop missed a 0.5-second outage. After the fix, the same outage triggered a new lease only
on the affected link. A 3.8-second outage cleared the connected route before renewal. The interface named
`wlan0` was virtual. The check did not exercise a radio or verify a default gateway.

## Next check

Boot [Wi-Fi recovery](../../../crates/tools-lab/README.md#optional-recovery-wi-fi) with Ethernet attached.
Briefly interrupt each link in turn. Verify a fresh [lease announcement](../../../crates/tools-lab/recovery/lease)
on UART for the affected interface, continued access on the other link and a successful `pctl status` at
the renewed address. Include a down and up transition within one polling interval.
