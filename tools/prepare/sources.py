"""Materialize checksummed Pi and compiler inputs under build/, outside the checkout sources."""
from functools import cache
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

import progress

RAW = "https://raw.githubusercontent.com/"


@cache
def installer_tool():
    if os.geteuid() == 0:
        raise ValueError("Build installer tools as an unprivileged user")
    tools = str(Path(__file__).resolve().parents[1])
    if tools not in sys.path:
        sys.path.append(tools)
    from freestanding import build_host_tool
    return build_host_tool("tools-installer")


def installer_output(data, *args, failure):
    result = subprocess.run([installer_tool(), *args], input=data, capture_output=True)
    if result.returncode:
        raise ValueError(result.stderr.decode().rstrip("\n") or failure)
    return result.stdout


def digest(path, label=None):
    with path.open("rb") as f:
        if not label:
            return hashlib.file_digest(f, "sha256").hexdigest()
        result = hashlib.sha256()
        progress.stream(label, f, path.stat().st_size, result.update)
        return result.hexdigest()


def fetch(out, url, expected):
    if out.is_file() and digest(out) == expected:
        return out
    print("Fetching", out.name, flush=True)
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out.parent) as tmp:
        part = Path(tmp) / out.name
        subprocess.run(["/usr/bin/curl", "-q", "-fSL", "--proto", "=https", "--retry", "2",
                        "--connect-timeout", "20", "-o", part, url], check=True)
        if digest(part) != expected:
            raise ValueError(f"Checksum mismatch for {out.name}")
        part.replace(out)
    return out


def helper(directory):
    source = fetch(directory / "apfs_grow.c",
                   RAW + "Cam396/ProjectMalum/2ef08c9931a2e3b185496e7c0b7191d1db89caf1/malum-xlate/apfs_grow.c",
                   "6989f51e67e71be2b7c33d96a31cf086c08fccb13ab0b6dae35cfc3eefdaca13")
    binary = directory / "apfs_grow"
    subprocess.run(["/usr/bin/xcrun", "clang", "-arch", "arm64", "-Os", source, "-o", binary], check=True)
    subprocess.run(["/usr/bin/codesign", "--verify", "--strict", binary], check=True)
    return binary


def runtime(inputs, *, intel):
    manifest = Path(__file__).resolve().parents[2] / "media/hevc/spi/HEADERS.sha"
    mode = "intel" if intel else "arm"
    plan = installer_output(manifest.read_bytes(), "downloads", mode, failure="Failed to select runtime downloads")
    for line in plan.decode().split("\n"):
        if line == "remove-rosetta":
            (inputs / "apple/RosettaUpdateAuto.pkg").unlink(missing_ok=True)
        else:
            name, url, expected = line.split("\t")
            fetch(inputs / name, url, expected)
    deps = inputs / "pydeps"
    if not (deps / ".ready").exists():
        with tempfile.TemporaryDirectory(dir=inputs) as tmp:
            subprocess.run([sys.executable, "-m", "pip", "install", "--target", tmp,
                            "--only-binary=:all:", "Mako==1.4.3", "MarkupSafe==3.0.4", "packaging==26.4", "PyYAML==6.0.5"], check=True)
            shutil.copytree(tmp, deps, dirs_exist_ok=True)
            (deps / ".ready").touch()
