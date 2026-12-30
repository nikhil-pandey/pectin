# P124 · An early UART interrupt might overlap the first reset

[Tracker](../README.md) / [Open](README.md) · Serial · Inherited · Seen at `e9b4180`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

[Port publication](../../../drivers/serial/pl011.cpp) checks that the UART is idle with interrupts masked.
It then [enables the vector](../../../drivers/gpio/header.cpp) before calling `stop()` without the port lock.
The interrupt handler takes the lock and reads the active flag that `stop()` updates. A pending interrupt
delivered during that window could overlap the access. The port starts zeroed. Both pump implementations
return on an inactive port before accessing either queue.

## Next check

Check whether the controller can deliver an already pending or spurious interrupt between routing
and reset with the UART mask clear. In the final Pi pass, trace the first interrupt, reset and activation
with an idle peer and one sending continuously. Check that the first receive event reaches the consumer.

December 30, 2026 · Linux ARM64 · 26B131 target. Source review confirmed the order in the C++ reference
and Rust-backed driver. The two synthetic links do not model interrupt delivery. No overlap was reproduced.

At `1df7a85a` the publication path calls `initialStop()` in native code. The handler checks the active
flag before lending the queues to Rust. The same ordering question applies to the initial flag write.
