# P056 · Clang 18 emits an unresolved display copy

[Tracker](../README.md) / [Open](README.md) · Build · Seen at `5c1c86f`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

On December 28, 2026, the [synthetic driver link](../../../kernel/interfaces/build.py) on Linux ARM64 failed with
Clang 18.1.8. [The display parser](../../../drivers/display/tint.hpp) produced an external `memmove` call for the
72-byte matrix copy. Compiling the display unit from `5c1c86f`, `2f9a18b` and `bc4962e` reproduced the reference.
The complete synthetic driver suite linked with Clang 22.1.8 at `eac4409`.

## Next check

Check the supported compiler versions with `--compile-only --synthetic-kpi`. An inline copy from the validated
local matrix eliminated the reference in an isolated compile. Verify the full link and the display tests before
changing the driver.
