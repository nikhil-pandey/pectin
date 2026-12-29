# P098 · Wi-Fi image verification expects an older boot layout

[Tracker](../README.md) / [Open](README.md) · Wi-Fi · Predates the Rust migration · Seen at `cc34ed2`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

The [standalone verifier](../../../tests/wifi/verify_wifi_image.py) assumes an earlier Stage 1 layout. Its
`trustcache` lookup tries prefix sizes `0x2000` and `0x4000`. The [packer](../../../kernel/pack.py) has
reserved `0x6000` since at least `967b21c`. The lookup misses the intended offset even before `check_image`
checks memory. No build, installer or [Wi-Fi suite](../../../tests/wifi.sh) invokes this script in the repository.

The verifier subtracts 5 MiB for the 4 MiB framebuffer and 1 MiB panic region used at `967b21c`. The
framebuffer grew to 8 MiB in `bbbca68`. The [Rust planner](../../../crates/tools-image-builder/src/memory.rs)
preserves that change. [P066](066-boot-memory-layout.md) records the corresponding 4 GB board measurement.

## Host verification

On December 29, 2026, a Linux ARM64 host (6.6.164.1-1.azl3) built synthetic 26B131 images with the Python
reservations at `000f4ee` and the Rust reservations at `cc34ed2`. Both gave the same results. With an
8,193-byte EL2 fixture, the first record after EL2 started at `0x8040`. The verifier looked at `0x4040`
and `0x6040`. The isolated memory check read the packed boot arguments and serialized tree as follows.

| Packer `--mem-gb` | Managed MiB | Verifier expects MiB | Result |
| ---: | ---: | ---: | --- |
| 3 | 2,999 | 3,003 | Incorrect memory layout |
| 7 | 7,095 | 7,099 | Incorrect memory layout |
| 15 | 15,287 | — | No command-line input for this profile. Direct lookup raises `KeyError`. |

The fixtures used placeholder payloads. The complete verification of a baseline and exact radio inputs remains open.

## Next check

Run the standalone command on matching baseline and wireless images with the exact EL2 and kernel sizes and
firmware files. Verify the current prefix and all three memory profiles independently. Preserve the unique
record lookup, baseline comparison, firmware identity and bounds checks. Confirm that an incorrect reservation
or a mismatched baseline still fails.
