# P122 · A transmit copy error could leave stale Ethernet bytes

[Tracker](../README.md) / [Open](README.md) · Ethernet · Inherited · Seen at `61b7dea`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

When a packet cannot be mapped directly, [the driver](../../../drivers/ethernet/eth_rp1_macb.cpp)
copies it into the shared linear transmit buffer. The code at `34a6d31` and `61b7dea` ignores the
result of `kpi_mbuf_copydata` and proceeds with cache maintenance and submission. If a copy can fail
for an admitted packet, bytes from an earlier frame could remain in the buffer.

## Next check

Verify the packet length contract against the mbuf chain and check the copy failure path with a controlled
mapping failure. Confirm whether the driver can publish a descriptor after an incomplete copy. Check
the linear buffer's ownership and the retry and drop counters with sustained fragmented traffic.

December 30, 2026 · Linux ARM64 · 26B131 target. Source inspection only. No copy failure was reproduced.
