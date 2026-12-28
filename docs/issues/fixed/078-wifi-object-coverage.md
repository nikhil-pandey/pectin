# P078 · Check native Wi-Fi Rust code in the synthetic build

[Tracker](../README.md) / [Fixed](README.md) · Build · Seen at `5ef3059` · Fixed in `07b91af`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

On December 28, 2026, the [driver builder](../../../kernel/interfaces/build.py) on macOS 27.3 (26C62)
selected 46 Wi-Fi and radio exports with synthetic KPIs. The 26B131 native configuration selected 81, including
36 absent from the synthetic object. The two sets overlap. During migration, an early version of the
[Skywalk selector](../../../crates/driver-wifi/src/skywalk.rs) pulled a bounds panic into the production object.
The native link check caught it. The synthetic build had no caller for that code. Checked lookup resolved the
panic dependency before the selector landed in `5ef3059`.

The synthetic build now runs the same kernel object checks on a separate relocatable object containing every
`pectin_*` export from the Wi-Fi archive. Only symbol names qualify. Archive member headings are excluded.
The inspection object stays outside the driver link. Native Wi-Fi still requires the verified kernelcache.

## Verification

With LLVM 23.1.8 on Apple silicon, the inspection object contained all 85 exported names, including all four
Skywalk entries. Both configurations' selected symbols were subsets. The synthetic driver ELF, production driver
ELF and kernelcache each matched their previous outputs byte for byte. Runtime verification passed for both
signed ARM slices. The hosted LLVM 22 run is pending. This check covers freestanding code generation only.
