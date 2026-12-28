"""Build a private Pi 5 recovery overlay on macOS. Never write directly to a card."""

import argparse
import hashlib
from pathlib import Path
import shutil
import subprocess
import tempfile

SOURCE = Path(__file__).resolve().parent / "recovery"
ALPINE = "cadf5b1ceae665537c3daac0b3e822af6849387c351d6fb6167e28719978ba32"
MODULE = "usr/lib/modules/6.18.68-0-rpi/kernel/net/packet/af_packet.ko"


def checksum(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def extract(archive, member, target, mode=0o644):
    with target.open("wb") as output:
        subprocess.run(["tar", "-xOf", archive, member], check=True, stdout=output)
    target.chmod(mode)


def populate(root, alpine, key, output):
    for name in ("dev", "sys", "proc", "tmp", "etc/ssh", "boot", "var/empty", "run", "root/.ssh",
                 "bin", "sbin", "lib", "usr/lib/ssh", "usr/bin", "usr/sbin", "usr/local/sbin"):
        (root / name).mkdir(parents=True, exist_ok=True)
    packages = alpine / "apks/aarch64"
    for package, files in {
        "musl": ["lib/ld-musl-aarch64.so.1"],
        "zlib": ["usr/lib/libz.so.1.4"],
        "libcrypto3": ["usr/lib/libcrypto.so.3"],
        "busybox": ["bin/busybox"],
        "openssh-server": ["usr/sbin/sshd", "usr/lib/ssh/sshd-session", "usr/lib/ssh/sshd-auth"],
    }.items():
        archive, = packages.glob(f"{package}-[0-9]*.apk")
        for name in files:
            extract(archive, name, root / name, 0o755)
    (root / "lib/libc.musl-aarch64.so.1").symlink_to("ld-musl-aarch64.so.1")
    (root / "usr/lib/libz.so.1").symlink_to("libz.so.1.4")
    for name in ("sh mount umount hostname mkdir ip insmod sleep ifconfig udhcpc flock sed sha256sum "
                 "df head wc dd mv sync cat").split():
        (root / "bin" / name).symlink_to("busybox")
    extract(alpine / "boot/initramfs-rpi", MODULE, root / "lib/af_packet.ko")
    (root / "etc/passwd").write_text("root:x:0:0:root:/root:/bin/sh\nsshd:x:22:22:sshd:/var/empty:/bin/false\n")
    (root / "etc/group").write_text("root:x:0:\nsshd:x:22:\n")
    (root / "etc/shadow").write_text("root:*:19000:0:99999:7:::\nsshd:!:19000:0:99999:7:::\n")
    (root / "etc/shadow").chmod(0o600)
    for name in ("init", "etc/lease", "usr/local/sbin/pctl-recovery"):
        shutil.copyfile(SOURCE / Path(name).name, root / name)
        (root / name).chmod(0o755)
    shutil.copyfile(SOURCE / "sshd_config", root / "etc/ssh/sshd_config")
    public = key.read_text().strip()
    if not public.startswith("ssh-ed25519 ") or "\n" in public:
        raise ValueError("Expected one Ed25519 public key")
    subprocess.run(["ssh-keygen", "-lf", key], check=True)
    (root / "root/.ssh/authorized_keys").write_text("restrict " + public + "\n")
    host = root / "etc/ssh/ssh_host_ed25519_key"
    subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", host], check=True)
    (output / "known_hosts").write_text("pctl-recovery " + host.with_suffix(".pub").read_text())
    obj = root.parent / "tryboot.o"
    subprocess.run(["clang", "--target=aarch64-linux-gnu", "-c", SOURCE / "tryboot.S", "-o", obj], check=True)
    subprocess.run(["ld.lld", "-static", "-o", root / "usr/local/sbin/tryboot", obj], check=True)


def prepare(archive, original, key, output):
    if checksum(archive) != ALPINE:
        raise ValueError("Expected Alpine Raspberry Pi 3.25.1 aarch64")
    output.mkdir(mode=0o700, parents=True)
    boot = output / "BOOT"
    recovery = boot / "recovery"
    recovery.mkdir(parents=True)
    config = (original / "config.txt").read_text()
    if config.splitlines().count("kernel=kernel_2712.img") != 1 or "armstub=" in config:
        raise ValueError("Unexpected Pectin config")
    config += "\n[all]\narmstub=pctl-stub.bin\n"
    (boot / "pctl-original.txt").write_text(config)
    (boot / "tryboot.txt").write_text(config)
    shutil.copyfile(original / "armstub8-2712.bin", boot / "pctl-stub.bin")
    shutil.copyfile(SOURCE / "config.txt", boot / "config.txt")
    shutil.copyfile(SOURCE / "cmdline.txt", recovery / "cmdline.txt")
    with tempfile.TemporaryDirectory(dir=output) as temporary:
        work = Path(temporary)
        alpine = work / "alpine"
        alpine.mkdir()
        subprocess.run(["tar", "-xzf", archive, "-C", alpine], check=True)
        for name in ("bcm2712-rpi-5-b.dtb", "bcm2712d0-rpi-5-b.dtb", "overlays/bcm2712d0.dtbo"):
            if checksum(alpine / name) != checksum(original / name):
                raise ValueError(f"Device tree mismatch for {name}")
        shutil.copyfile(alpine / "boot/vmlinuz-rpi", recovery / "linux.img")
        root = work / "rootfs"
        populate(root, alpine, key, output)
        files = [original / "cmdline.txt", original / "kernel_2712.img", boot / "config.txt",
                 boot / "pctl-original.txt", boot / "pctl-stub.bin"]
        (root / "etc/boot.sha256").write_text("".join(f"{checksum(p)}  {p.name}\n" for p in files))
        subprocess.run(["tar", "--no-mac-metadata", "--uid", "0", "--gid", "0", "--format=newc",
                        "-czf", recovery / "initramfs.gz", "-C", root, "."], check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for argument in ("archive", "original", "key", "output"):
        parser.add_argument(argument, type=Path)
    prepare(**vars(parser.parse_args()))
