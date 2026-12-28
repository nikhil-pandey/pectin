# Per-drive boot settings

[`./pectin-prepare`](../../tools/prepare/README.md) uses this local host tool to render two BOOT files on the
preparation Mac. [layout.py](../../tools/prepare/layout.py) creates the GPT partition UUID and stages the files
before building the FAT volume. The tool runs without elevated privileges and has no drive or volume interface.

## Installer interface

The [command](src/main.rs) reads a UTF-8 template from standard input. It writes the complete rendered text to
standard output or reports an error on standard error and exits unsuccessfully.

| Arguments | Input and effect |
| --- | --- |
| `cmdline ROOT HDMI UART` | Bind the [command template](../../config/cmdline.txt) to the macOS partition UUID. Preserve default spacing and update the console, quiet and verbose options for other selections. |
| `config UART CONSOLE FAN` | Apply firmware logging, board-specific header UART edits and the optional quiet fan curve to the runtime's [firmware configuration](../../config/config.txt). |

The [installer options](../../tools/prepare/README.md#boot-settings) supply the modes. The renderer checks them
again, including the verbose HDMI and UART conflict and the requirement to enable logging for the header console.

Source-based drive preparation builds the renderer through [Bazel](BUILD.bazel) once per invocation. A build or
rendering error stops preparation. Even on a verified runtime cache hit, the installer renders fresh files. The
renderer and command template are per-drive inputs, outside the [runtime source key](../../tools/prepare/prepare.py).
The `build` command stops before drive assembly.

An explicit `--runtime` keeps the existing toolchain-independent path. It uses `prebuilt_boot_command` and
`prebuilt_boot_config` in [layout.py](../../tools/prepare/layout.py), which also serve as the Python reference.
It never runs a host renderer from the supplied runtime. The format 5 receipt and signature checks are unchanged.

## Host checks

Run the two [translated cases](src/tests.rs) and the [installer suite](../../tools/prepare/test_prepare.py) from
the repository root. The file-backed installation check stops before creating a FAT volume.

```sh
bazelisk test --lockfile_mode=error //crates/tools-installer:tests
python3 -B tools/prepare/test_prepare.py
```

To compare renderers, pass the same UUID, templates and modes to both sets of functions in `layout.py`.
Compare the UTF-8 output bytes and rejection messages, including the final newline, board filters and fan settings.
Keep the Python reference until the [installer and hardware checks](../../docs/rust-host-tools.md#verification)
are complete and the prebuilt installation path can use its replacement without a source-build toolchain.
