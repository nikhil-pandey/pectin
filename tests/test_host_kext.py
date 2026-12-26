"""Release-independent checks for the kext that makes room for the drivers."""
import struct
import unittest
from unittest import mock

from kernel.interfaces import host_kext


class HostKextTests(unittest.TestCase):
    def setUp(self):
        base = host_kext.VIRT_BASE
        entries = ((base, 0, "start"), (base + 16, 5, "control start"))
        patcher = mock.patch.object(host_kext, "ENTRIES", entries)
        patcher.start()
        self.addCleanup(patcher.stop)
        function = struct.pack("<4I", host_kext.BTI_C, host_kext.PACIBSP, 1, 2)
        self.image = bytearray(function * 2 + b"<dict>" + host_kext.MUTABLE_COPY * 2 + b"</dict>")

    def test_retire(self):
        size = len(self.image)
        host_kext.retire(self.image)
        self.assertEqual(struct.unpack_from("<8I", self.image),
                         (host_kext.BTI_C, 0x52800000, host_kext.RET, 2,  # mov w0, #0
                          host_kext.BTI_C, 0x528000A0, host_kext.RET, 2))  # mov w0, #5
        self.assertEqual(self.image[32:].split(), [b"<dict>", b"</dict>"])
        self.assertEqual(len(self.image), size)

    def test_reject_other_code_or_plist(self):
        for change in (slice(4, 8), slice(20, 24), slice(40, 41)):
            image = bytearray(self.image)
            image[change] = bytes(len(image[change]))
            with self.assertRaises(RuntimeError):
                host_kext.retire(image)


if __name__ == "__main__":
    unittest.main()
