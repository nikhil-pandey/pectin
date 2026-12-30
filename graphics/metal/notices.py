"""Bundle inputs shared by source builds and the independent prebuilt verifier."""
from pathlib import Path
import subprocess

PROJECT = Path(__file__).resolve().parents[2]
NAME = "PectinMetal"
PRINCIPAL = "PectinV3DDevice"
RESOURCE = Path("Contents/Resources/THIRD_PARTY_NOTICES.txt")


def notice_sections(project):
    licenses = project / "third_party/licenses"
    return [
        ("pectin", project / "LICENSE"),
        ("Cypress Wi-Fi firmware", licenses / "cypress.txt"),
        ("Bluetooth firmware package notice (BCM-LEGAL.txt)", licenses / "broadcom.txt"),
        ("Cam396", licenses / "cam396.txt"),
        ("HEVC context tables from HM-16.22", licenses / "hm.txt"),
        ("Rust standard libraries (HEVC and graphics)", licenses / "rust.txt"),
        ("WebKit interface declarations", licenses / "webkit.txt"),
        ("LLVM and compiler-rt", licenses / "llvm.txt"),
        ("Mesa", licenses / "mesa.txt"),
        ("Mesa build dependencies", licenses / "mesa-runtime.txt"),
        ("Trusted Firmware-A", licenses / "tf-a.txt"),
        ("Trusted Firmware-A build dependencies", licenses / "tf-a-runtime.txt"),
        ("IMX219 settings adapted from Zephyr\nCopyright (c) 2022-2023 Circuit Valley\n"
         "Copyright (c) 2024-2025 tinyVision.ai Inc.", licenses / "zephyr.txt"),
        ("Raspberry Pi 5 model in the picture for About This Mac", licenses / "raspberry-pi.txt"),
    ]


def bundle_inputs(bundle):
    """Use the same metadata and notice order for production and standalone staging."""
    args = [bundle, NAME, PRINCIPAL, bundle / RESOURCE]
    for title, path in notice_sections(PROJECT):
        args.extend((title, path))
    return args


def stage_bundle(tool, bundle):
    """Stage the unsigned resources independently for the notice checks."""
    subprocess.run([tool, "--bundle", *bundle_inputs(bundle)], check=True)


def runtime_notices(project=PROJECT):
    """Prebuilt verification must work without a host toolchain."""
    blocks = []
    for title, path in notice_sections(project):
        notice = path.read_bytes()
        if not notice.strip():
            raise ValueError(f"Empty license notice at {path}")
        blocks.append(title.encode() + b"\n\n" + notice)
    return b"\n\n".join(blocks)


def verify_notices(bundle):
    path = bundle / RESOURCE
    if not path.is_file() or path.read_bytes() != runtime_notices():
        raise ValueError(f"Missing or outdated notices in {bundle.name}. Rebuild the runtime.")
