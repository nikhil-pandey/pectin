# Kernel build inputs

The [driver build](../../kernel/interfaces/build.py) builds this dependency-free host tool through
[Bazel](BUILD.bazel). It runs on the build Mac and on the Linux compile-only worker. The binary stays on the
host. An installation using a prebuilt runtime never needs it.

## Power button

The [generator](src/power_button.rs) translates [gen_pwrbtn_kpi.py](../../kernel/interfaces/gen_pwrbtn_kpi.py)
at `17b1f41` for macOS 27.2.1 (26B131). It resolves the IOHIDEventService symbols and checks the five override
slots shared by the [power button](../driver-power/src/button_service.rs) and
[thermal sensors](../driver-sensors/src/smc_service/thermal.rs). Each AppleVirtualPlatformButtons
override must appear at exactly one slot that also holds its base implementation in the base table.
The two tables must be equally long. When present, the usual destructor and metaclass symbols must occupy
their standard slots.

The host command uses the same [symbol and vtable readers](../../kernel/interfaces/bindings.py) as the other
driver bindings. This keeps the kernel image, platform tools and file publication in the parent process.

- `power-button --inputs` lists required symbols, optional symbols and the two vtable names on three lines.
  The driver build returns a line of decimal addresses for each symbol group with `-` for missing entries,
  then the decoded words of each table on its own line. When a required symbol is absent, it sends only
  the first line so the generator can diagnose the missing symbols before any vtable access.
- `power-button --reference IMAGE` reads these lines from standard input. The image path identifies the
  translated input in diagnostics. The command returns a progress message, linker definitions and method
  rows separated by NUL bytes. Each row contains a name and a decimal value. The driver build writes
  `pwrbtn_kpi_addrs.ld` and combines the rows with the common class slots in the startup table.
- `power-button --synthetic` returns the same three fields with an empty progress message, the original
  placeholder addresses and the compile-only slot numbers. The driver build permits these inputs only with
  `--compile-only` and rejects them for native Wi-Fi.

For the existing synthetic link, run `python3 kernel/interfaces/build.py --compile-only --synthetic-kpi` with
the [CI toolchain](../../.github/workflows/ci.yml). Compare linker addresses and slot values against the Python reference
in a separate output directory. Repeat with the verified 26B131 translated image before hardware verification.
