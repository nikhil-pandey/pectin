"""Run CPU entry and the EL1 fast path on an emulated Cortex-A76, without Apple media."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import os
import selectors
import time
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(root / "tools"))
from freestanding import build_archive

shim = root / "kernel/shim"
translation = root / "kernel/translation"
tests = root / "tests/cpu"
compiler = ["aarch64-elf-gcc", "-ffreestanding", "-nostdlib", "-mcpu=cortex-a76", "-mgeneral-regs-only"]


def run(image, machine, expected, seconds):
    command = ["qemu-system-aarch64", "-machine", machine, "-cpu", "cortex-a76",
               "-nodefaults", "-display", "none", "-serial", "stdio", "-nic", "none", "-kernel", image]
    with subprocess.Popen(command, stdout=subprocess.PIPE) as vm, selectors.DefaultSelector() as poll:
        try:
            poll.register(vm.stdout, selectors.EVENT_READ)
            deadline = time.monotonic() + seconds
            line = b""
            while b"\n" not in line:
                if not poll.select(max(0, deadline - time.monotonic())):
                    raise TimeoutError(f"Incomplete result: {line!r}")
                chunk = os.read(vm.stdout.fileno(), 128)
                if not chunk or len(line) > 256:
                    raise RuntimeError(f"Unexpected console: {line!r}")
                line += chunk
            if line != expected:
                raise RuntimeError(line)
            return line.decode().strip()
        finally:
            vm.terminate()
            vm.wait(timeout=3)


def entry(work):
    image = work / "entry.elf"
    build = [*compiler, "-Os", "-I", shim, "-T", shim / "resident.ld",
             "-Wl,--defsym=resident_base=0x40080000,-e,test_entry",
             shim / "cpu.S", tests / "entry.S", tests / "handlers.c", "-o", image]
    small = subprocess.run([*build, "-Wl,--defsym=resident_bytes=2048"], capture_output=True)
    if not small.returncode or b"resident" not in small.stderr:
        raise RuntimeError("The linker did not reject an undersized reservation")
    subprocess.run([*build, "-Wl,--defsym=resident_bytes=65536"], check=True)
    return run(image, "virt,virtualization=on", b"PASS CPU entry and frame\n", 5)


def fast_path(work):
    # The C reference and production platform_float receive the same random
    # register frames and are compared against the same header-only oracle.
    expected = b"PASS fast path for undefined instructions\n"
    sources = [tests / "fast_path_entry.S", tests / "fast_path.c",
               translation / "fast_path.S", translation / "x86_float.S"]
    build = [*compiler, "-O2", "-Wall", "-Wextra", "-Werror", "-ffixed-x18", "-mstrict-align",
             "-I", translation, "-Wl,-Ttext=0x40080000,--no-warn-rwx-segments"]
    reference = work / "fast_path_c.elf"
    subprocess.run([*build, *sources, "-o", reference], check=True)
    run(reference, "virt", expected, 30)

    image = work / "fast_path_rust.elf"
    archive = build_archive("kernel-el1")
    subprocess.run([*build, "-DPECTIN_RUST_EL1", "-ffunction-sections", "-fdata-sections",
                    "-Wl,--gc-sections", *sources, translation / "el1_bindings.c", archive, "-o", image],
                   check=True)
    return run(image, "virt", expected, 30)


with tempfile.TemporaryDirectory() as directory, ThreadPoolExecutor() as pool:
    for result in pool.map(lambda test: test(Path(directory)), (entry, fast_path)):
        print(result)
