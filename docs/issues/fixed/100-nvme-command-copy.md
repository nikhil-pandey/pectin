# P100 · NVMe command tagging pulled in a copy that uses x18

[Tracker](../README.md) / [Fixed](README.md) · Build · Introduced in `290ca95` · Fixed in `7891679`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

On December 29, 2026, the [driver object check](../../../kernel/interfaces/build.py) rejected
`driver_nvme.o` in the synthetic KPI build on ARM64 Azure Linux 3.0. XNU reserves x18. The first
rejected instruction was `ldrb w18, [x16, #0x2]` at offset `0x6c` inside `memcpy`.

The [admin queue](../../../crates/driver-nvme/src/queue.rs) copied a 64-byte command before assigning
its tag. The ARM64 object had two call relocations to `memcpy`, at offset `0x64` in the startup submit
method and `0x68` in `pectin_nvme_admin`. The linked copy routine used w18 in three instructions.
The [host fixtures](https://github.com/nikhil-pandey/pectin/blob/844f343917ed950db0ee229b1a8a35eac318ea21/tests/drivers/nvme_host_test.cpp) and the freestanding replay matched
the original commands and replies even though the object was unsuitable for the kernel.

Each submission now owns a writable command. The [native adapter](../../../drivers/storage/nvme/nvme_bcm2712.cpp)
passes standalone submissions by value. Startup supplies private commands directly. Rust assigns the tag
in place without changing any shared template or weakening the object check.

## Verification

On December 29, 2026, five NVMe targets passed in four host profiles after `7891679`. The 32,768-case
comparison matched all 85,886,256 bytes across the C++ reference, previous Rust, release Rust and the
freestanding object. It covered queue wrap, ID mismatch, late completion and immediate slot reuse.

At `326e738`, both diagnostic settings and the build retaining all driver exports passed the instruction
checks on ARM64 Azure Linux 3.0. None of the three objects contained `memcpy` or a call relocation to it.

## Next check

Repeat the object checks after compiler updates. [P082](../open/082-reserved-register.md) remains open.
Verify controller startup and completion on the reference board at the final hardware pass. Track
[polled I/O completion ownership](../open/073-nvme-polled-completions.md) separately.
