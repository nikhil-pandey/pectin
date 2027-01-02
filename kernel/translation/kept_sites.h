#pragma once

// FlagM instructions that flag_sites.rs could not remove, by physical address, so that each is analyzed
// once. The driver allocates the table. The EL1 shim fills it, and fast_path.S emulates what it finds
// there. An outdated entry only means that its instruction is emulated.
#define KEPT_SITES 16384u
