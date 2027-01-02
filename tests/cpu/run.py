"""Run CPU entry, the EL1 fast path and the emulated instructions on an emulated Cortex-A76, without Apple media."""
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


def run(image, machine, expected, seconds, *options):
    command = ["qemu-system-aarch64", "-machine", machine, "-cpu", "cortex-a76",
               "-nodefaults", "-display", "none", "-serial", "stdio", "-nic", "none", "-kernel", image, *options]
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
             "-Wl,--defsym=resident_base=0x40080000,-e,test_entry,--gc-sections",
             shim / "cpu.S", tests / "entry.S", entry_archive.result(), "-o", image]
    small = subprocess.run([*build, "-Wl,--defsym=resident_bytes=2048"], capture_output=True)
    if not small.returncode or b"resident" not in small.stderr:
        raise RuntimeError("The linker did not reject an undersized reservation")
    subprocess.run([*build, "-Wl,--defsym=resident_bytes=65536"], check=True)
    return run(image, "virt,virtualization=on", b"PASS CPU entry and frame\n", 5)


def run_el1(work, name, expected, seconds, *options, sources, flags, archive):
    """Link the CPU fixture with EL1 and the production assembly."""
    image = work / f"{name}.elf"
    subprocess.run([*compiler, *flags, "-Wall", "-Wextra", "-ffixed-x18", "-mstrict-align",
                    "-I", translation, "-Wl,-Ttext=0x40080000,--no-warn-rwx-segments",
                    "-ffunction-sections", "-fdata-sections", "-Wl,--gc-sections",
                    *sources, tests / "thread_stubs.S", archive.result(), "-o", image], check=True)
    return run(image, "virt", expected, seconds, *options)


def fast_path(work):
    # The C headers independently predict the resulting register frames.
    return run_el1(work, "fast_path", b"PASS fast path for undefined instructions\n", 30,
                   flags=["-O2", "-Werror"], archive=el1_archive,
                   sources=[tests / "fast_path_entry.S", tests / "fast_path.c",
                            translation / "fast_path.S", translation / "x86_float.S"])


def emulation(work):
    return run_el1(work, "emulation", b"PASS unaligned atomics and runs of complex instructions\n", 120, "-smp", "4",
                   flags=["-Os", "-Werror", "-fno-pic", "-Wl,--wrap=user_swap"], archive=el1_archive,
                   sources=[tests / "emulation_entry.S", tests / "emulation.c", translation / "x86_float.S",
                            translation / "complex_float.S", translation / "unaligned.S"])


def device_memory(work):
    return run_el1(work, "device_memory", b"PASS emulated access to device memory\n", 10,
                   flags=["-O2", "-Wl,-e,test_entry"], archive=device_archive,
                   sources=[tests / "device_memory_entry.S", translation / "x86_float.S", translation / "complex_float.S"])


with tempfile.TemporaryDirectory() as directory, ThreadPoolExecutor() as pool:
    entry_archive = pool.submit(build_archive, "kernel-el2", target="qemu_entry")
    el1_archive = pool.submit(build_archive, "kernel-el1")
    device_archive = pool.submit(build_archive, "kernel-el1", target="qemu_device_memory")
    for result in pool.map(lambda test: test(Path(directory)), (entry, fast_path, emulation, device_memory)):
        print(result)
