# Pectin EL2 services

[CPU entry and exception vectors](../../kernel/shim/cpu.S) save the general registers, PC and processor
state in the [EL2 frame](src/entry.rs). The assembly and Rust definitions independently check the offsets
and 16-byte stack allocation.

The [CPU runner](../../tests/cpu/run.py) links the production vectors with the
[test entry](../../tests/cpu/entry.S) and `//crates/kernel-el2:qemu_entry`. This
[mock callback](src/qemu_entry.rs) replaces
[`tests/cpu/handlers.c` at 093e22ef](https://github.com/nikhil-pandey/pectin/blob/093e22ef/tests/cpu/handlers.c).
It checks the stack alignment, saved processor state and all 31 registers before advancing the saved PC.
The runner requires the linker to reject a 2 KiB reservation and accept 64 KiB before starting the guest.
