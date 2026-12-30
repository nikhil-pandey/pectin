"""Generate the BCM2712 CABAC initialization rows from HM-16.22.

Pass the unmodified ContextTables.h from the reference software. See
ACKNOWLEDGMENTS.md for its source and license.
"""
from pathlib import Path
import subprocess
import sys


def generate(source):
    root = Path(__file__).resolve().parents[2]
    (root / "build/hevc").mkdir(parents=True, exist_ok=True)
    subprocess.run([
        "bazelisk", "--ignore_all_rc_files", "build", "--lockfile_mode=error", "-c", "opt",
        "--repo_env=ASPECT_TOOLS_TELEMETRY=-all", "--symlink_prefix=build/hevc/contexts-bazel-",
        "//crates/hevc-bitstream:generate-contexts",
    ], cwd=root, check=True)
    generator = root / "build/hevc/contexts-bazel-bin/crates/hevc-bitstream/generate-contexts"
    result = subprocess.run([generator], input=source, capture_output=True)
    if result.returncode:
        raise ValueError(result.stderr.decode().rstrip())
    if result.stderr:
        sys.stderr.buffer.write(result.stderr)
    return result.stdout.decode()


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("usage: contexts.py PATH/TO/ContextTables.h")
    sys.stdout.write(generate(Path(sys.argv[1]).read_bytes()))
