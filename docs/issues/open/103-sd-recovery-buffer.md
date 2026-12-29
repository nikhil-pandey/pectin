# P103 · SD recovery can overwrite a pending write

[Tracker](../README.md) / [Open](README.md) · Storage · Inherited from C++ · Seen at `d62631b`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Pending |

A successful SD write must transfer exactly the caller's bytes, including after a speed reduction.
The [buffered path](../../../crates/driver-block/src/block.rs) copies the bytes into the controller
buffer once. After repeated failures, [retry](../../../crates/driver-sdhci/src/retry.rs) can reinitialize
the card at a lower speed. [Verification](../../../crates/driver-sdhci/src/bus.rs) reuses the front of
the same buffer for two reads and saves a copy at byte 4096. When the same card comes back, the driver
can submit the modified buffer and report success. The slot lock serializes callers but does not
separate these nested uses.

## Host evidence

On December 29, 2026, an in-memory ARM64 Linux controller replay under Clang AddressSanitizer and
UndefinedBehaviorSanitizer compared [the original C++](../../../drivers/storage/sdhci/sdhci_bcm2712.cpp),
Rust at `460c128` and `d62631b`, and the linked ARM64 driver at `d62631b`. No physical media was used.

The controller started at 200 MHz with three failures in 99 commands. It received a 16-sector buffered
write at LBA 40. Three failed attempts triggered a speed reduction to 100 MHz. Two four-sector reads
verified the same card. The fourth write attempt reported success. In all four builds, verification
data replaced 4,096 of 8,192 intended bytes in sectors 40–43 and 48–51. Programmed I/O and buffered
DMA both reproduced the failure. The controls without failures wrote all intended bytes.

## Next check

Keep the pending payload intact across speed verification. Repeat the failure and control cases with
ordinary, raw and partition writes using a simulated controller. Include failed recovery, short transfers,
replacement media and first-attempt direct DMA. Reserve real-device checks for disposable media in the
final hardware pass.
