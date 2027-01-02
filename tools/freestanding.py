"""Build host tools and inspect support archives for the freestanding AArch64 target."""
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
# The installer signature check can invoke the Rosetta build directly,
# before kernel/build.py adds the Homebrew LLVM tools to PATH.
LLVM_BIN = Path("/opt/homebrew/opt/llvm/bin") if sys.platform == "darwin" else Path()


def build_host_tool(component: str) -> Path:
    (ROOT / "build/kernel").mkdir(parents=True, exist_ok=True)
    subprocess.run([
        "bazelisk", "--ignore_all_rc_files", "build", "--lockfile_mode=error", "-c", "opt",
        "--repo_env=ASPECT_TOOLS_TELEMETRY=-all", "--symlink_prefix=build/kernel/host-bazel-",
        f"//crates/{component}",
    ], cwd=ROOT, check=True)
    return (ROOT / "build/kernel/host-bazel-bin/crates" / component / component).resolve(strict=True)


def build_archive(component: str, *flags: str, target: str | None = None) -> Path:
    # The assembly saves general registers only. EL1 and Rosetta reserve x18.
    options = ["-Ctarget-feature=+reserve-x18,+lse", "-Copt-level=s", "-Cpanic=abort",
               "-Crelocation-model=static", *flags]
    (ROOT / "build/kernel").mkdir(parents=True, exist_ok=True)
    label = f"//crates/{component}"
    output = component
    crate = "pectin_" + component.replace("-", "_")
    if target is not None:
        label += f":{target}"
        output += f"-{target}"
        crate = target
    prefix = f"build/kernel/{output}-bazel-"
    subprocess.run([
        "bazelisk", "--ignore_all_rc_files", "build", "--lockfile_mode=error", "-c", "opt",
        "--repo_env=ASPECT_TOOLS_TELEMETRY=-all", f"--symlink_prefix={prefix}",
        "--platforms=@rules_rs//rs/platforms:aarch64-unknown-none-softfloat",
        *[f"--@rules_rust//rust/settings:extra_rustc_flag={flag}" for flag in options],
        label,
    ], cwd=ROOT, check=True)
    archive = ROOT / (prefix + "bin") / "crates" / component / f"lib{crate}.a"
    return archive.resolve(strict=True)


def verify_code(path: Path, *, reserve_x18: bool = True, relocatable: bool = False) -> None:
    """Check the linked instructions, including any retained Rust runtime code."""
    symbols = subprocess.check_output([LLVM_BIN / "llvm-nm", path], text=True)
    if re.search(r"rust_begin_unwind|rust_eh_personality|panic_fmt", symbols):
        raise ValueError(f"Unexpected panic runtime in {path}")
    if not relocatable and re.search(r"\bU\s", symbols):
        raise ValueError(f"Unresolved symbols in {path}")

    listing = subprocess.check_output([LLVM_BIN / "llvm-objdump", "-d", "--no-show-raw-insn", path], text=True)
    for line in listing.splitlines():
        instruction = re.match(r"\s*[0-9a-f]+:\s+(.*)", line)
        if not instruction:
            continue
        text = instruction[1]
        if re.search(r"\b[bhsdqvz][0-9]+\b|<unknown>", text) or (reserve_x18 and re.search(r"\b[wx]18\b", text)):
            raise ValueError(f"Unsupported instruction in {path}: {line}")
