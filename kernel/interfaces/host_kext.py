"""Retire Apple's Xsan file system (acfs), whose code and data make room for the drivers.

It still loads, because XNU charges memory to the loaded kext that contains the caller.
"""
import struct

from ..translation.el1 import VIRT_BASE

BTI_C = 0xD503245F
PACIBSP = 0xD503237F
RET = 0xD65F03C0

# (address, result, what). Each function keeps its `bti c`.
ENTRIES = (
    (0xFFFFFE0009AE1830, 0, "acfs start"),
    (0xFFFFFE0009AE1CA8, 0, "acfs stop"),
    # The control kext calls into acfs. KERN_FAILURE keeps it from offering its devices.
    (0xFFFFFE0009B217B0, 5, "acfsctl start"),
)
# With this key, XNU would restore the kext's original data when it unloads the kext.
MUTABLE_COPY = b"<key>OSMutableSegmentCopy</key>\n\t\t\t<true/>"


def retire(kc: bytearray) -> None:
    for address, result, name in ENTRIES:
        offset = address - VIRT_BASE
        found = struct.unpack_from("<II", kc, offset)
        if found != (BTI_C, PACIBSP):
            raise RuntimeError(f"unexpected instructions at {name} ({address:#x}): {found[0]:#010x} {found[1]:#010x}")
        struct.pack_into("<II", kc, offset + 4, 0x52800000 | result << 5, RET)  # mov w0, #result; ret
    if kc.count(MUTABLE_COPY) != 2:
        raise RuntimeError("Expected OSMutableSegmentCopy in acfs and acfsctl")
    kc[:] = kc.replace(MUTABLE_COPY, b" " * len(MUTABLE_COPY))
