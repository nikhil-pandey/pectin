import subprocess
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from graphics.metal.notices import PROJECT, RESOURCE, stage_bundle, verify_notices


class NoticeTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run([
                "bazelisk", "--ignore_all_rc_files", "build", "--lockfile_mode=error",
                "--repo_env=ASPECT_TOOLS_TELEMETRY=-all", f"--symlink_prefix={root}/bazel-",
                "//crates/graphics-metal:prepare-slice",
            ], cwd=PROJECT, check=True)
            bundle = root / "PectinMetal.bundle"
            stage_bundle(root / "bazel-bin/crates/graphics-metal/prepare-slice", bundle)
            cls.notices = (bundle / RESOURCE).read_bytes()

    def test_includes_every_notice(self):
        data = self.notices
        for path in [PROJECT / "LICENSE", *(PROJECT / "third_party/licenses").glob("*.txt")]:
            with self.subTest(path=path):
                self.assertIn(path.read_bytes(), data)
        self.assertIn(b"Copyright (c) 2026 Project Malum contributors", data)
        self.assertIn(b"Circuit Valley", data)
        self.assertIn(b"tinyVision.ai Inc.", data)

    def test_rejects_missing_or_stale_resource(self):
        with TemporaryDirectory() as directory:
            bundle = Path(directory)
            path = bundle / RESOURCE
            with self.assertRaises(ValueError):
                verify_notices(bundle)
            path.parent.mkdir(parents=True)
            path.write_bytes((PROJECT / "LICENSE").read_bytes())
            with self.assertRaises(ValueError):
                verify_notices(bundle)
            path.write_bytes(self.notices)
            verify_notices(bundle)
