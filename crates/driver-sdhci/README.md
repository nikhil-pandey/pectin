# Pectin SDHCI

The [controller](../../drivers/storage/sdhci/sdhci_bcm2712.cpp) waits for a card-detect interrupt or poll
timeout. [Hotplug detection](src/card.rs) waits 150 ms after an insertion, then checks five samples 5 ms
apart. Removal needs three independent absence readings 10 ms apart. An unavailable GPIO cannot confirm
removal. A failed insertion waits for confirmed removal before another insertion can start.

The [monitor adapter](src/ffi/card.rs) runs [card initialization](src/start.rs) directly under the slot lock.
It rechecks presence before each of two attempts. A card still present after the first failure gets another
300 ms to settle. The driver publishes the online flag before unlocking and registers the block device
afterward. Each attempt clears the new card's speed limit and health counters. A [speed reduction](src/retry.rs)
on the same card retains them.

See [startup media inspection](../driver-storage/README.md#inspecting-sd-startup-media) for GPT handling.
The [host workloads](BUILD.bazel) cover SD commands and transfers. Check insertion, failed initialization,
removal and reinsertion with a non-root card in the [final Pi pass](../../docs/rust-migration.md#final-pi-verification).
