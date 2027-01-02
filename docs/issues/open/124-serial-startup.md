# P124 · An early UART interrupt might overlap the first reset

[Tracker](../README.md) / [Open](README.md) · Serial · Inherited · Seen at `e9b4180`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

The [Rust port](../../../crates/driver-serial/src/service.rs) checks that the UART is idle with interrupts
masked. It then [enables the vector](../../../crates/driver-gpio/src/interrupts.rs) before the
[initial reset](../../../crates/driver-serial/src/service/device.rs) outside the port lock.
At `a31741f9` the initial flag accesses use relaxed atomics. An inactive interrupt avoids borrowing the
queues. Whether the first interrupt can overlap the device clear is still unverified.

## Next check

Check whether the controller can deliver an already pending or spurious interrupt between routing
and reset with the UART mask clear. In the final Pi pass, trace the first interrupt, reset and activation
with an idle peer and one sending continuously. Check that the first receive event reaches the consumer.

December 30, 2026 · Linux ARM64 · 26B131 target. Source review confirmed the order in the C++ reference
and Rust-backed driver. The two synthetic links do not model interrupt delivery. No overlap was reproduced.

At `1df7a85a` the publication path calls `initialStop()` in native code. The handler checks the active
flag before lending the queues to Rust. The same ordering question applies to the initial flag write.
