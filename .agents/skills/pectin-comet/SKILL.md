---
name: pectin-comet
description: >-
  Use the GL.iNet Comet KVM over Tailscale or LAN for Pi HDMI observation, keyboard and mouse checks,
  and virtual media verification. Use when diagnosing remote console access or planning a visual boot check.
---

# Observe Pectin through the Comet

[Choose a lab connection](../../../crates/tools-lab/README.md#choose-a-lab-connection) before moving cables.
For live driver checks or hardware probes, use [macOS SSH](../pectin-macos-ssh/SKILL.md) directly on the Pi.
The Comet can stay offline for SSH, kernel trials and UART capture.

## Identify the endpoint

The Comet has its own OS, network address, web terminal and storage. Its terminal runs on the KVM.
The Pi's recovery SSH address comes from [UART](../pectin-debug-probe/SKILL.md). Connecting to the Comet
over Tailscale does not by itself establish a route to the Pi or the Mac's USB Debug Probe.

1. On the controlling machine use `tailscale status` to identify the intended KVM peer locally. Set `KVM` to
   that peer's verified name or tailnet address. Check `tailscale ping --c 1 "$KVM"`. Keep the peer list private.
2. Open the verified peer over HTTPS. On the LAN, `https://192.168.1.51/` is an **example**. Confirm the device
   before entering credentials. See [GL.iNet's Tailscale guide](https://docs.gl-inet.com/kvm/en/faq/remote_access_via_tailscale/).
3. Have the operator handle sign-in. For a self-signed certificate use a trusted local pin or verify the certificate
   through a trusted channel. Stop on an identity mismatch. Keep credentials, pins and session data out of Git,
   chat, command arguments and logs.
4. Check the model, firmware and live input in the [Comet console](https://docs.gl-inet.com/kvm/en/user_guide/gl-rm1/console_guide/).
   Observe first. Sending input, switching media and restarting hardware require appropriate scope.

## Choose the connection for the task

| Goal | Connection and evidence |
| --- | --- |
| Verify a startup logo | Connect Pi HDMI output to Comet HDMI input. Watch from before reset. Capture the actual frame privately. UART alone cannot confirm pixels. |
| Send keys or present media | Connect the Comet's USB data port to a Pi USB host port. HDMI can work even when Pi USB fails. |
| Verify USB input | Check enumeration over macOS SSH, then confirm a visible pointer movement or harmless key event on the Pi with permission. |
| Deploy a kernel | Use [pctl](../pectin-pctl/SKILL.md) over a route to the Pi's wired network. The KVM can be offline. |
| Capture a crash | Keep the probe on the Mac. Preserve UART before cycling only the Pi. The KVM needs independent power for continuous video. |

With one Ethernet cable, moving it from the Comet to the Pi allows recovery DHCP and SSH but interrupts wired KVM
access. Coordinate the interruption. Simultaneous video and deployment need network connectivity for both devices.

## Verify virtual media only when requested

On a Comet RM1V2 running V1.7.0 release3, a 64-byte text file round-tripped over Tailscale on the KVM's attached
USB storage. The API required authentication. The check left media disconnected. The Comet can present a
USB device to the Pi. Uploads do not write the Pi's SD card. USB boot and remote power control remain unverified.

- For a read-only check, use the console or an authenticated `GET /api/msd`. Check enabled, online, busy, capacity,
  free space, and both `drive.connected` and `drive_partition.connected` when present. HTTP 401 requires authentication.
- For an authorized round trip, use a hidden password prompt with HTTPS Basic authentication on the verified host.
  Stop on an authentication failure, unavailable storage, a busy device or connected media. Use a fresh filename
  and harmless text. Send the raw bytes to `POST /api/msd/write?image=NAME`, check HTTP and JSON success, then
  compare the exact bytes from `GET /api/msd/read?image=NAME`. Report any file left behind.
- [Presenting files to the Pi](https://docs.gl-inet.com/kvm/en/tutorials/how_to_share_files_between_controlling_device_and_controlled_device/)
  is a separate operation. Preserve existing mounts. Eject from the target before disconnecting shared storage.
  Keep private images and Apple media off the KVM unless the operator explicitly requests an authorized transfer.
