# CYW43455 Bluetooth

The [native bring-up thread](../../drivers/bluetooth/bluetooth_cyw43455.cpp) verifies the HCD handoff and CRC,
configures the pins and power cycles the controller. It can make two attempts before registering the serial port.
During each attempt, [Rust](src/boot.rs) runs the synchronous H4 exchange before the UART interrupt is enabled.
The original C++ exchange at revision `d43c94f` remains available under `PECTIN_CPP_REFERENCE`.

Rust starts at 115,200 baud, tries the 3 Mbps ROM download rate and enters the minidriver. It checks each record
before requesting its payload through the [shared radio reader](../platform-firmware/src/radio.rs). Each read uses
an aligned 32-bit device access, including the final partial word. After launch, Rust returns to 115,200 baud
and reads the running firmware version.

The driver then asks the board mailbox for the address and falls back to Ethernet if necessary. This happens
between the two [Rust calls](src/ffi/boot.rs) because the mailbox uses its own Rust transport. Rust applies the
original address adjustment when lookup succeeded, programs the address in little-endian order and verifies
the operational 3 Mbps link. Native callbacks provide register access, uptime, short delays, sleeps and logging.

The receive loop drains each event and keeps the prefix that fits the caller's 16 or 32 scratch bytes. This avoids
a freestanding copy that used XNU's reserved x18 register. Every caller can inspect the four-byte completion header.
The version request consumes twelve bytes only after a successful reply of at least that length.

The [host framing fixture](../../tests/drivers/bluetooth_host_test.cpp) and
[port model](../../tests/drivers/bluetooth_port_test.cpp) exercise the later H4 stream and worker.
The [SDIO fixture](../../tests/wifi/test_wifi_sdio.cpp) checks the shared word reader and Bluetooth descriptor.
Cold startup and pairing with Wi-Fi active remain part of final Pi verification.
