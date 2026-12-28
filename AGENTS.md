# Working on Pectin

Pectin is migrating to Rust. Follow the [Rust migration rules and plan](docs/rust-migration.md) for every port.

Pectin runs macOS directly on Raspberry Pi hardware. It adapts Apple's kernelcache and injects drivers into a separate boot image. Additional user-space components, such as the Metal driver, are installed separately. Apple's original system files remain untouched.

The standard Raspberry Pi 5 with 8 GB of RAM is our reference board. **A change that works there is good to go.** When possible, also test on other models such as the CM5, Pi 500 and Pi 500+, and vary the RAM size and boot drive.

Start with [README.md](README.md). Verify release-specific assumptions against the build you are targeting. Keep this checkout usable on its own.

The project is called **Pectin**. Capitalize the name in documentation, messages and commit text. Use lowercase "pectin" only for the stylized word logo and in identifiers such as commands, paths and URLs.

## Delegation

Use only `gpt-6.3-astra` subagents with `medium` or `xhigh` reasoning and `fork_turns="none"`. Keep briefs minimal.
Give the goal, relevant document and essential constraints. Leave implementation choices to the agent.

## Design philosophy

Aim for the experience Apple would deliver if it officially supported Raspberry Pi hardware.

Follow macOS conventions for user interaction, system integration and application compatibility. Respect Raspberry Pi conventions for hardware, firmware, configuration and expandability. Prefer native integration wherever possible. Preserve the identity and capabilities of the Raspberry Pi.

**Honor both sets of conventions whenever possible.** When they conflict, verify the constraints on each platform and compare how the options affect users and existing installations. In the relevant subsystem documentation, explain what you chose, why, which alternatives you considered and what tradeoffs you accepted.

| Area | Design goal |
| --- | --- |
| System Information | Report the actual Raspberry Pi model, memory and processor. |
| Wi-Fi and Bluetooth | Use native macOS menus, pairing dialogs and network settings. |
| Displays | Let users configure resolution, scaling and refresh rate in System Settings. |
| Cooling | Follow the Raspberry Pi firmware fan curve by default and expose temperature and fan speed to macOS apps. |
| GPIO | Preserve the Raspberry Pi pinout and GPIO numbering while providing native macOS interfaces. |
| Boot | Respect Raspberry Pi firmware, boot order, `config.txt` and `cmdline.txt` while keeping macOS startup quiet and familiar. |
| Applications | Make existing macOS apps work without Pi-specific modifications. |
| Branding | Avoid unnecessary Pectin branding, custom control panels and replacement utilities. |

### Hardware identity and capabilities

Prefer information obtained directly from the hardware or firmware. Discover values at runtime whenever possible. Avoid hardcoded identities, fabricated measurements and unsupported capability claims.

Compatibility with macOS may require translating, synthesizing or overriding reported information. Allow such exceptions when justified by a verified requirement. Keep them as narrowly scoped as possible and document their purpose, tradeoffs and impact.

Use the hardware the Raspberry Pi provides whenever it fits the task: hardware accelerators, DMA, IOMMUs, CPU instruction extensions and interrupts over software implementations, PIO and polling loops. Verify what the silicon actually supports against Raspberry Pi hardware documentation and firmware device trees—do not assume Apple-silicon hardware that the Pi lacks, and do not leave Pi hardware unused when it can offload work.

Use software or polling only when the hardware lacks the capability, during early startup before interrupts and DMA are available, or when macOS deliberately requires it for a specific scenario (such as a polled path alongside an interrupt-driven one). Keep such paths narrowly scoped to that scenario and document why they exist.

### Configuration, flags and diagnostics

Prefer native macOS interfaces—frameworks, preferences, telemetry and system logging—and native Raspberry Pi configuration—`config.txt`, firmware overlays and the Device Tree—over custom boot arguments, environment variables, flag files, IORegistry properties or wrapper utilities.

**Aim for Raspberry Pi tutorials to work as written.** Where Raspberry Pi OS uses `config.txt` or `cmdline.txt`, prefer the same lines with the same effect, and ship useful ones turned on in [config/](config/). Exceptions are allowed, for example for settings that macOS keeps in System Settings. Consider them carefully and document why.

Hardware discovered at runtime should work out of the box without opt-in boot arguments. Reserve custom flags for narrowly scoped diagnostics, keep normal startup quiet and free of bring-up self-tests, and retire superseded fallbacks, polling paths and parallel implementations once the native path is verified on the reference board.

## Before implementing

- During the C-to-Rust migration, preserve behavior and run the existing tests against Rust. Defer optimization,
  including new hardware acceleration. Isolate and record only fixes required for a correct port. Track other bugs separately.
- **Explain non-obvious tradeoffs, constraints and departures from existing patterns before coding. Get the user's approval before choosing a fallback.**
- Start from a documented requirement, reproduced failure or verified interface. Check exact names, case, values, units and layouts against specifications, SDK headers, Raspberry Pi hardware documentation and—when matching macOS behavior—a reference Mac running the target build. Resolve uncertainty with a focused test or diagnostic. Avoid speculative code paths.
- Preserve platform identity, compatibility with existing disks, AMFI enforcement and user consent. Investigate failed integrity checks before changing expected values.
- Before removing a workaround, identify its trigger and test both the normal and affected paths. When a hardware-backed or native path replaces a workaround, software fallback or bring-up probe, remove the old path instead of maintaining both.

## Project structure

Group code by responsibility and lifetime. Separate build tools, user-space components and kernel code. Keep portable
logic independent of platform integration. Existing native sources remain authoritative until their ports are verified.

Put first-party Rust packages directly under `crates/<subsystem>-<component>/`. Keep the workspace flat. Use modules
inside a crate for implementation details. Split crates only for distinct responsibilities or compilation boundaries.
Use kebab-case directories, `pectin-<name>` Cargo packages and snake_case Rust modules.

| Area | Responsibility |
| --- | --- |
| [kernel/](kernel/) and `crates/kernel-*` | CPU compatibility, ABI bindings, driver injection, startup and image assembly |
| [config/](config/), [platform/](platform/) and `crates/platform-*` | Firmware profiles, shared board support and device trees |
| [drivers/](drivers/) and `crates/driver-*` | Kernel drivers grouped by hardware subsystem |
| [graphics/](graphics/) and `crates/graphics-*` | Metal, shader compilation, compositing and GPU submission |
| [media/](media/) and `crates/hevc-*` | HEVC command processing, decoding and VideoToolbox integration |
| [tools/rosetta/](tools/rosetta/) and `crates/rosetta-*` | Intel application compatibility |
| [tools/](tools/README.md) and `crates/tools-*` | Installer and utilities. Document where each runs, what it changes and required privileges. |
| [third_party/](third_party/) | External build recipes, patches and license texts |
| [tests/](tests/) and [docs/](docs/) | Regression tests, hardware probes, guides and measured limitations |

Follow the language's filename conventions and nearby examples, such as `snake_case` for C++ and `UpperCamelCase` for Swift types and their files. When a custom identifier is genuinely needed, use `pectin` for the project and C++ namespace, `Pectin` for globally registered classes, `PECTIN_` for environment variables and `pectin_` for boot arguments. Trace callers and persistent identifiers before renaming inherited symbols.

## Rust build and validation

Write safe Rust. Use `#![forbid(unsafe_code)]` in safe crates. Where a native or hardware interface requires
`unsafe`, deny it by default and confine exceptions to the smallest reviewed boundary. Keep ordinary callers safe.
Follow the [Rust safety rules](docs/rust-migration.md#rust-safety) and document each safety obligation.

Build and test every crate with Bazel. Keep Cargo and Bazel lockfiles in sync. Declare precise inputs for cache reuse.
Only trusted post-merge builds may populate shared caches. PR gates must never write to them. Keep private inputs,
signing and lab work off BuildBuddy. Follow the [cache and CI policy](docs/rust-migration.md#cache-and-ci-policy).

## Third-party work and licenses

The [MIT license](LICENSE) covers original Pectin code and documentation. Third-party material retains its own terms. Read [ACKNOWLEDGMENTS.md](ACKNOWLEDGMENTS.md) and the [distribution notes](docs/runtime.md#runtime-distribution) before importing or replacing material.

- **Dependencies.** Discuss new dependencies with maintainers before adopting them in place of independent work. Keep upstream archives external. Pin and verify inputs, track patches and build scripts in [third_party/](third_party/), and keep manual builds and [installer downloads](tools/prepare/sources.py) in sync.
- **Rust crates.** Declare published dependencies in Cargo manifests and resolve them through Bazel. Keep vendored
  material under `third_party/`. Review licenses and bundled notices when dependency versions or features change.
- **Adaptations.** Record the upstream path and revision or digest, Pectin destination, retained material and modifications. Link both implementations when comparing them. Review mixed files function by function. Renaming or translating code leaves its origin unchanged. Preserve credit when authorship is uncertain.
- **Independent implementations.** Design from verified interfaces and observable requirements. Record influential references even when no code is copied.
- **Attribution.** Preserve copyright, license and modification notices alongside adapted material. Update `ACKNOWLEDGMENTS.md` for significant contributions and required credits. Retain Cam396's Project Malum credit for the kernelcache approach and reused work.
- **Packaged notices.** Recheck generated data, headers and statically linked components when dependencies or build options change. Add notice texts to [third_party/licenses/](third_party/licenses/) and register them in [graphics/metal/notices.py](graphics/metal/notices.py). Run `make test-notices`, then rebuild and verify affected bundles. Never edit a signed bundle in place.

Keep Apple media, firmware blobs, local inputs, build outputs, credentials and lab data out of Git. Build and signature checks grant no redistribution rights.
