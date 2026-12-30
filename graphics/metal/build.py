#!/usr/bin/env python3
"""Build a signed universal Metal plug-in with the HEVC provider.

With --intel it also has a slice for Intel apps in Rosetta 2, without the HEVC provider.
"""
import os
import hashlib
import subprocess
import sys
from pathlib import Path

from notices import NAME, PRINCIPAL, stage_bundle

PROJECT = Path(__file__).resolve().parents[2]
SCRATCH = Path(os.environ["PECTIN_OUTPUT"]) / "Library/GPUBundles"
WORK = PROJECT / "build/graphics" / NAME
BUNDLE = SCRATCH / (NAME + ".bundle")
INTEL = "--intel" in sys.argv[1:]


def bundle_cdhash(arch: str) -> str:
    report = subprocess.run(
        ["/usr/bin/codesign", "-d", "--arch", arch, "-vvv", str(BUNDLE)],
        stderr=subprocess.PIPE, text=True, check=True).stderr
    hashes = [l[7:] for l in report.splitlines() if l.startswith("CDHash=")]
    if len(hashes) != 1 or len(hashes[0]) != 40 or len(bytes.fromhex(hashes[0])) != 20:
        raise ValueError(f"Invalid final {arch} CDHash")
    return hashes[0]


def build_rust() -> tuple[Path, Path]:
    """Build the ARM64 HEVC provider and host slice tool without remote cache or reporting."""
    subprocess.run([
        "bazelisk", "--ignore_all_rc_files", "build", "--lockfile_mode=error", "-c", "opt",
        "--repo_env=ASPECT_TOOLS_TELEMETRY=-all", "--action_env=MACOSX_DEPLOYMENT_TARGET=15.0",
        "--@rules_rust//rust/settings:extra_rustc_flag=-Ctarget-cpu=cortex-a76",
        "--symlink_prefix=build/graphics/bazel-",
        "//crates/graphics-metal:prepare-slice",
        "//crates/hevc-videotoolbox",
    ], cwd=PROJECT, check=True)
    # Keep host tests from redirecting the production link to a debug archive.
    crates = WORK.parent / "bazel-bin/crates"
    provider = crates / "hevc-videotoolbox/libpectin_hevc_videotoolbox.a"
    return provider.resolve(strict=True), (crates / "graphics-metal/prepare-slice").resolve(strict=True)


def main() -> None:
    hevc = PROJECT / "media/hevc"
    webkit = Path(os.environ["PECTIN_INPUTS"]) / "webkit"
    for line in (hevc / "spi/HEADERS.sha").read_text().splitlines():
        expected, name = line.split()
        header = webkit / name
        if not header.is_file() or hashlib.sha256(header.read_bytes()).hexdigest() != expected:
            raise SystemExit(f"Missing or mismatched {header}. See docs/runtime.md for the pinned WebKit headers.")

    SCRATCH.mkdir(parents=True, exist_ok=True)
    hevc_archive, adapter = build_rust()
    mode = "intel" if INTEL else "arm"
    subprocess.run([adapter, "--link", PROJECT, WORK, mode, webkit, hevc_archive, PRINCIPAL], check=True)

    # Seal the final universal bundle, including Info.plist. A thin linker
    # signature does not cover bundle metadata. Export only the signed bytes.
    stage_bundle(adapter, BUNDLE)
    exe = BUNDLE / "Contents/MacOS" / NAME
    subprocess.run([adapter, "--merge", WORK, mode, exe], check=True)
    exe.chmod(0o755)
    subprocess.run(["/usr/bin/codesign", "--force", "--sign", "-", "--timestamp=none",
                    str(BUNDLE)], check=True)
    subprocess.run(["/usr/bin/codesign", "--verify", "--strict", "--all-architectures",
                    str(BUNDLE)], check=True)
    hashes = {arch: bundle_cdhash(arch) for arch in ["arm64", "arm64e"] + ["x86_64"] * INTEL}
    raw = exe.read_bytes()
    sha = hashlib.sha256(raw).hexdigest()
    (SCRATCH / "CDHASHES.txt").write_text("".join(f"{arch:6} {value}\n" for arch, value in hashes.items()))
    print(f"BUNDLE={BUNDLE}")
    print(f"OUT_SIZE={len(raw)}")
    print(f"OUT_SHA256={sha}")
    for arch, value in hashes.items():
        print(f"CDHASH_{arch.upper()}={value}")


if __name__ == "__main__":
    main()
