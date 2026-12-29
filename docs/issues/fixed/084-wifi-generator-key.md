# P084 · Include the native Wi-Fi linker script generator in the installer cache key

[Tracker](../README.md) / [Fixed](README.md) · Build · Seen at `9c4c52b` · Fixed in `2eb1cd0`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

The [driver builder](../../../kernel/interfaces/build.py) invokes the
[Wi-Fi binding generator](../../../kernel/interfaces/gen_wifi_native_boot.py), which imports
[`verify`](../../../tests/wifi/verify_wifi_native_wcl.py) to write `wifi_native_wcl_addrs.ld`.
The driver link uses those addresses. The [installer](../../../tools/prepare/prepare.py) omitted the verifier
from `source_key`, so editing it alone could reuse a runtime built with older bindings.

The installer now hashes the verifier alongside the other runtime build inputs. Explicit `--runtime` installs
continue to check the receipt and signatures without comparing source keys.

## Verification

On December 28, 2026, a temporary fixture on Apple silicon running macOS 27.3 (26C62) changed only the verifier.
At `9c4c52b` both 26B131 source keys stayed the same. After the fix, the edit changed both keys, with Intel apps
enabled and disabled, and reverting it restored both values. Running the verifier on the translated 26B131 image
reproduced the existing driver linker script byte for byte. Cache selection runs on the host.
