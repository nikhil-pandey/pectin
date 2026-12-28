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
el1_bindings = root / "crates/kernel-el1/native/el1_bindings.c"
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
             "-Wl,--defsym=resident_base=0x40080000,-e,test_entry",
             shim / "cpu.S", tests / "entry.S", tests / "handlers.c", "-o", image]
    small = subprocess.run([*build, "-Wl,--defsym=resident_bytes=2048"], capture_output=True)
    if not small.returncode or b"resident" not in small.stderr:
        raise RuntimeError("The linker did not reject an undersized reservation")
    subprocess.run([*build, "-Wl,--defsym=resident_bytes=65536"], check=True)
    return run(image, "virt,virtualization=on", b"PASS CPU entry and frame\n", 5)


def run_el1(work, name, expected, seconds, *options, sources, flags, c_sources=(), rust_flags=()):
    """Run each workload against the C reference and the production Rust archive."""
    build = [*compiler, *flags, "-Wall", "-Wextra", "-ffixed-x18", "-mstrict-align",
             "-I", translation, "-Wl,-Ttext=0x40080000,--no-warn-rwx-segments"]
    reference = work / f"{name}_c.elf"
    subprocess.run([*build, *sources, *c_sources, "-o", reference], check=True)
    run(reference, "virt", expected, seconds, *options)

    image = work / f"{name}_rust.elf"
    subprocess.run([*build, "-DPECTIN_RUST_EL1", "-ffunction-sections", "-fdata-sections",
                    "-Wl,--gc-sections", *rust_flags, *sources, tests / "thread_stubs.c",
                    el1_bindings, archive.result(), "-o", image], check=True)
    return run(image, "virt", expected, seconds, *options)


def fast_path(work):
    # Both implementations receive the same random register frames and use the same header-only oracle.
    return run_el1(work, "fast_path", b"PASS fast path for undefined instructions\n", 30,
                   flags=["-O2", "-Werror"],
                   sources=[tests / "fast_path_entry.S", tests / "fast_path.c",
                            translation / "fast_path.S", translation / "x86_float.S"])


def emulation(work):
    return run_el1(work, "emulation", b"PASS unaligned atomics and runs of complex instructions\n", 120, "-smp", "4",
                   flags=["-Os", "-Werror", "-fno-pic"], rust_flags=["-Wl,--wrap=user_swap"],
                   sources=[tests / "emulation_entry.S", tests / "emulation.c", translation / "x86_float.S",
                            translation / "complex_float.S", translation / "unaligned.S"],
                   c_sources=[translation / "el1_shim.c", translation / "float_path.c"])


def device_memory(work):
    return run_el1(work, "device_memory", b"PASS emulated access to device memory\n", 10,
                   flags=["-O2", "-Wl,-e,test_entry"],
                   sources=[tests / "device_memory.c", translation / "x86_float.S", translation / "complex_float.S"],
                   c_sources=[translation / "el1_shim.c", translation / "float_path.c"])


with tempfile.TemporaryDirectory() as directory, ThreadPoolExecutor() as pool:
    archive = pool.submit(build_archive, "kernel-el1")
    for result in pool.map(lambda test: test(Path(directory)), (entry, fast_path, emulation, device_memory)):
        print(result)
