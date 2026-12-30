# P123 · Ethernet link and filter changes may race

[Tracker](../README.md) / [Open](README.md) · Ethernet · Inherited · Seen at `c9a3b77`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

The [Ethernet driver](../../../drivers/ethernet/eth_rp1_macb.cpp) updates link speed, duplex and
carrier from the worker. Native interface requests read these fields and can change the promiscuous
filter while the worker is consulting it. The MDIO transaction lock does not cover these operations.
If the callbacks can run concurrently, settings could be mixed across two link states.

## Next check

Confirm whether XNU serializes the relevant callbacks with the worker. Change interface flags and read
the negotiated media during repeated cable reconnects. Compare published carrier, PHY speed, duplex
and the active MAC filter. Verify packet reception in both filter modes.

December 30, 2026 · Linux ARM64 · 26B131 target. The native worker and interface handlers share these
fields in the comparison and production paths. No runtime overlap or stale setting was reproduced.
