#!/usr/bin/env python3 -I
"""metallib.py - read Apple .metallib archives (MTLB) offline.

Format notes (cross-checked against YuAo/MetalLibraryArchive, MIT, and the
macOS 27.2.1 system libraries):

  header (88 bytes, little endian)
    0x00 'MTLB'
    0x04 u16 target/platform flags, u16 file version major, u16 minor, ...
    0x10 u64 file size
    0x18 u64 function list offset, u64 function list size
    0x28 u64 public metadata offset, u64 size
    0x38 u64 private metadata offset, u64 size
    0x48 u64 bitcode offset, u64 size
  function list: u32 count, then per function: u32 entry size, tags.
    tag = 4-char name, u16 length, payload. ENDT ends the entry.
    NAME cstring; TYPE u8 (0 vertex, 1 fragment, 2 kernel, ...);
    HASH sha256 of the bitcode; OFFT 3 x u64 (public md, private md, bitcode)
    relative to the section starts; VERS u16 x4 (AIR major, minor, MSL major,
    minor); MDSZ u64 bitcode size; RFLT reflection blob ref.

System metallibs are sometimes fat Mach-O files (magic 0xcafebabe) whose
slices are per-GPU-family libraries. The AIR slice is the generic one.

Usage:
  metallib.py list FILE
  metallib.py extract FILE NAME OUT.bc
  metallib.py extract-all FILE DIRECTORY
  metallib.py slices FILE
"""
from pathlib import Path
import subprocess
import sys


def main(argv):
    if len(argv) < 3:
        print(__doc__)
        return 2
    root = Path(__file__).resolve().parents[2]
    (root / "build/graphics").mkdir(parents=True, exist_ok=True)
    subprocess.run([
        "bazelisk", "--ignore_all_rc_files", "build", "--lockfile_mode=error", "-c", "opt",
        "--repo_env=ASPECT_TOOLS_TELEMETRY=-all", "--symlink_prefix=build/graphics/reader-bazel-",
        "//crates/graphics-metal:metallib",
    ], cwd=root, check=True)
    reader = root / "build/graphics/reader-bazel-bin/crates/graphics-metal/metallib"
    result = subprocess.run([reader, *argv[1:]])
    if result.returncode == 2:
        print(__doc__)
    return result.returncode


if __name__ == "__main__":
    sys.exit(main(sys.argv))
