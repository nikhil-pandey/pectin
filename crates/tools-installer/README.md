# Partition map and per-drive boot settings

[`./pectin-prepare`](../../tools/prepare/README.md) uses this local host tool to generate the GPT partition map
and render two BOOT files on the preparation Mac. [layout.py](../../tools/prepare/layout.py) creates the UUIDs
and passes the same system partition UUID to both operations. The tool runs without elevated privileges and
has no drive or volume interface.

## Installer interface

The [command](src/main.rs) reads binary GUIDs or a UTF-8 template from standard input. It writes the result
to standard output or reports an error on standard error and exits unsuccessfully.

| Arguments | Input and effect |
| --- | --- |
| `gpt SIZE` | Read four type and partition GUID pairs followed by the disk GUID. Generate the [partition map](src/gpt.rs) for a drive of `SIZE` bytes. |
| `cmdline ROOT HDMI UART` | Bind the [command template](../../config/cmdline.txt) to the macOS partition UUID. Preserve default spacing and update the console, quiet and verbose options for other selections. |
| `config UART CONSOLE FAN` | Apply firmware logging, board-specific header UART edits and the optional quiet fan curve to the runtime's [firmware configuration](../../config/config.txt). |

The GPT input uses 16-byte GUIDs in on-disk order, starting with the store, BOOT, system and iBoot partitions.
The output starts with 34 sectors for the protective MBR, primary header and partition array. The final 33
sectors contain the backup array and header. Python reads the four byte ranges from the primary entries, pads
the start to 2 MiB to clear the store and schedules that write last.
The [Swift writer](../../tools/prepare/Sources/PectinSetup/Drive.swift) retains drive selection, identity checks,
transfer and read-back.

The [installer options](../../tools/prepare/README.md#boot-settings) supply the modes. The renderer checks them
again, including the verbose HDMI and UART conflict and the requirement to enable logging for the header console.

Source-based drive preparation builds the tool through [Bazel](BUILD.bazel) once per invocation. A build or
generation error stops preparation. Even on a verified runtime cache hit, the installer creates a fresh map and
BOOT files. The [runtime source key](../../tools/prepare/prepare.py) excludes the tool and command template
because both are per-drive inputs. The `build` command stops before drive assembly.

An explicit `--runtime` keeps the existing toolchain-independent path. It uses `prebuilt_partition_map`,
`prebuilt_boot_command` and `prebuilt_boot_config` in [layout.py](../../tools/prepare/layout.py). These functions
also serve as the Python reference. The installer never runs a host tool from the supplied runtime. The format 5
receipt and signature checks are unchanged.

## Host checks

Run the two [translated cases](src/tests.rs) and the [installer suite](../../tools/prepare/test_prepare.py) from
the repository root. The file-backed installation check stops before creating a FAT volume.

```sh
bazelisk test --lockfile_mode=error //crates/tools-installer:tests
python3 -B tools/prepare/test_prepare.py
```

To compare maps, supply the same root UUID and fix `uuid4()` in the comparison process to return identical
store, BOOT, iBoot and disk UUIDs in order. Compare both complete GPT buffers, partition tuples and size
rejections. The [installer suite](../../tools/prepare/test_prepare.py) runs `test_map` through Rust.

To compare renderers, pass the same UUID, templates and modes to both sets of functions in `layout.py`.
Compare the UTF-8 output bytes and rejection messages, including the final newline, board filters and fan settings.
Keep the Python reference until the [installer and hardware checks](../../docs/rust-host-tools.md#verification)
are complete and the prebuilt installation path can use its replacement without a source-build toolchain.
