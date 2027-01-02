# IOSerialFamily stream protocol

The [event codes and state bits](src/lib.rs) come from the original
[stream header](../../drivers/serial/stream.hpp) and `drivers/serial/line.hpp` at `1fdde29`.
The [RP1 PL011](../driver-serial/README.md) and [CYW43455](../driver-bluetooth/README.md) static libraries
use them directly. Each port applies its own queue thresholds. PL011 reports low water at or below a quarter
full. Bluetooth reports it below a quarter full.

Run `bazelisk test //crates/driver-serial-stream:tests` for the [PL011 checks](../driver-serial/src/tests.rs)
and both [Bluetooth port](../../tests/drivers/bluetooth_port_test.cpp) implementations.
