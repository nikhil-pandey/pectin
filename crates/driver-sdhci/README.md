# Pectin SDHCI

The [block service](src/ffi/media.rs) installs the card reports and ejection methods on the
IOBlockStorageDevice table. Each instance owns its identity strings, even after termination. The
generation check keeps an old service from ejecting a replacement card. A live card reports one
format even for a capacity count query with no output. Ejection powers down the slot under its
lock and the native owner updates registry properties after releasing the lock.

[Tuning](src/ffi/bus.rs) borrows the controller's live IOKit mapping. It accesses Host Control 1
as a 32-bit register at `0x28` and Host Control 2 as a 16-bit register at `0x3e`. The native slot
owner checks both offsets and keeps the mapping stable during each command.

The [controller](../../drivers/storage/sdhci/sdhci_bcm2712.cpp) waits for a card-detect interrupt or poll
timeout. [Hotplug detection](src/card.rs) waits 150 ms after an insertion, then checks five samples 5 ms
apart. Removal needs three independent absence readings 10 ms apart. An unavailable GPIO cannot confirm
removal. A failed insertion waits for confirmed removal before another insertion can start.

The [monitor adapter](src/ffi/card.rs) runs [card initialization](src/start.rs) directly under the slot lock.
It rechecks presence before each of two attempts. A card still present after the first failure gets another
300 ms to settle. The driver publishes the online flag before unlocking and registers the block device
afterward. Each attempt clears the new card's speed limit and health counters. A [speed reduction](src/retry.rs)
on the same card retains them.

The [power sequence](src/ffi/start.rs) uses [always-on GPIO Bank 0](../platform-bcm2712/src/aon.rs).
It configures pins 3 and 4 as outputs, then writes the 1.8 V and VCC levels. Each register update uses
the same lock as the ACT LED. An initialization pass waits 25 ms after powering down and another 25 ms
after restoring 3.3 V. CMD11 switches the I/O rail only after SDCLK stops and all four data lines fall.
The native controller checks signaling and restores the clock. Eject, removal and failed initialization
gate the clock and clear the host controls before powering down.

The [speed cases](src/bus/tests.rs) enter both the bus switch and the full Rust initializer. They preserve
the 256 capability masks, control register writes, failed tuning and read checks, expired time budget and
speed limits from `tests/drivers/sdhci_host_test.cpp`. The [startup workload](../driver-storage/src/bootdev_host.rs) links the production
[boot-device driver](../driver-storage/src/startup.rs) on Apple Silicon. Its [registry fixture](../driver-storage/src/bootdev_host/kpi.rs)
lends a page-aligned firmware tree for the driver's temporary mapping. The [SD probe](src/bootdev_host/disk.rs)
uses the same [inspector](src/ffi/inspect.rs), retry and PIO code as the driver. The [host reader](src/pio_fixture.rs)
checks each requested sector through the probe's block callback. The workload rejects any repair or write.
Run [the existing suite](../../tests/drivers/run_bootdev_tests.sh) with a local Raspberry Pi firmware tree.

See [startup media inspection](../driver-storage/README.md#inspecting-sd-startup-media) for GPT handling.
The [host workloads](BUILD.bazel) cover SD commands and transfers. Check insertion, failed initialization,
removal and reinsertion with a non-root card in the [final Pi pass](../../docs/rust-migration.md#final-pi-verification).
