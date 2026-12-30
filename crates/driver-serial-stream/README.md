# IOSerialFamily stream protocol

The [event codes and state bits](src/lib.rs) come from the original
[stream](../../drivers/serial/stream.hpp) and [line](../../drivers/serial/line.hpp) headers at `1fdde29`.
The [RP1 PL011](../driver-serial/README.md) and [CYW43455](../driver-bluetooth/README.md) static libraries
use them directly. Each port applies its own queue thresholds. PL011 reports low water at or below a quarter
full. Bluetooth reports it below a quarter full.

The existing [header](../../tests/drivers/header_test.cpp) and
[Bluetooth port](../../tests/drivers/bluetooth_port_test.cpp) workloads compare the drivers with their C++ paths.
