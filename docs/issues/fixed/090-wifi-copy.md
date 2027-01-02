# P090 · Keep Wi-Fi station copies from using x18

[Tracker](../README.md) / [Fixed](README.md) · Build · Seen during the port based on `fb64a6e` · Fixed in `09bc6e2`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

During the Wi-Fi port, the [ARM64 driver check](../../../kernel/interfaces/build.py) rejected
`ldrb w18, [x16, #0x2]` in `driver_wifi.o`. XNU reserves x18. Two calls brought in the freestanding
`memcpy`, which used w18 in three instructions.

- [`StationBss::copy_personal`](../../../crates/driver-wifi/src/station.rs) called `memcpy` at offset
  `0x30` to copy the six-byte BSSID. It now uses the existing bounded `write_field` loop.
- [`pectin_wifi_select_personal_bss`](../../../crates/driver-wifi/src/station_ffi.rs) called `memcpy`
  at offset `0x48` to move the 56-byte scan record returned by `as_bss`. The selector now borrows
  that record in place for the duration of the call.

The [native scan worker](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/drivers/wifi/cyw43455_link.cpp) still ranks each matching access point
before selection and calls the selection callback only after copying the chosen record. The kernel checks
are unchanged. The [x18 toolchain warning](../open/082-reserved-register.md) remains open.

## Verification

On December 28, 2026, on Apple silicon running macOS 27.3 (26C62), `check_rust_object` reproduced the
failure on the saved draft. With `09bc6e2`, the 26B131 and synthetic driver builds passed. Their Wi-Fi
objects selected 87 and 48 exports respectively. The [separate inspection object](078-wifi-object-coverage.md)
covered all 88 exports. None of the three objects contained `memcpy` or used x18.

All six C++ and Rust Wi-Fi host fixture pairs passed with matching output. The
[link tests](https://github.com/nikhil-pandey/pectin/blob/29bbbd5f2513faf490f5cc03646b8a90d7135769/tests/wifi/test_wifi_link.cpp) checked the BSSID of the selected access point
and scan retries. Joining and roaming on the Raspberry Pi 5 still need verification.
