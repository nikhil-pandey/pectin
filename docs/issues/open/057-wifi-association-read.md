# P057 · Missing association data may stall a WPA2 join

[Tracker](../README.md) / [Open](README.md) · Wi-Fi · Upstream `dbb7979`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

On December 28, 2026, review of the [station worker](../../../drivers/wifi/wifi_native_boot.cpp) found that
`confirm_assoc_rsn` runs once on the transition to Associated. If the
[firmware read](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/drivers/wifi/cyw43455_link.cpp) returns no RSN element, the worker still reports
association and records the transition. The [supplicant](../../../crates/driver-wifi/src/wpa2.rs) waits
for that element before replying to message 1. A transient read failure could stall this join until a new attempt.
The original C++ handshake tests passed with the element supplied before and after message 1.
The [ported tests](../../../crates/driver-wifi/src/tests/wpa2.rs) retain these cases. Neither version
exercises a failed firmware read in the worker.

## Next check

On 26B131, trace first joins after firmware startup and compare the association read, message 2 and connection
completion. Check whether a failed read can occur on the reference radio and whether a subsequent join recovers.
