# Pectin block storage

[Shared requests](../driver-block/src/block.rs) split SD and NVMe transfers into chunks. SD tries aligned physical segments
when the live controller supports ADMA2. A failed direct transfer still gets its buffered attempt. Writes copy
into the bounce buffer before transfer. Reads copy out after a successful transfer. The completion byte count
includes only chunks that finish both operations.

## Inspecting SD startup media

[Card inspection](../driver-block/src/gpt/card.rs) owns partition classification and the optional GPT header repair.
The [controller adapter](../driver-sdhci/native/card_layout.hpp) runs each requested transfer under the same
[SD controller lock](../../drivers/storage/sdhci/sdhci_bcm2712.cpp). Only the initialized bytes between
completed transfers are available to Rust. After an attempted header write, classification uses the prefix
read back from the card, even if the write reported failure.

The callback enters the controller's regular transfer path. DMA eligibility depends on the actual buffer
address. A failed attempt may require a line reset, a card-detect read, a stop command or clock tuning.
Recovery can reinitialize the card at a lower speed and compare its identity and capacity with the original.
These steps depend on live device results. The controller uses its own [Rust policy](../driver-sdhci/src/card.rs)
while it owns those operations. The partition parser needs no callback to classify individual entries.

Run `bazelisk test //crates/driver-storage:tests //crates/driver-sdhci:tests` for the existing host workloads.
Physical DMA, card removal and recovery remain in the [final Pi pass](../../docs/rust-migration.md#final-pi-verification).
