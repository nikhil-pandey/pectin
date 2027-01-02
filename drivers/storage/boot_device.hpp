#pragma once
/* Startup drive selection for Raspberry Pi 5 (macOS 27.2.1 vma2).
 *
 * The Pi firmware loads config.txt, cmdline.txt and kernel_2712.img from the FAT boot partition
 * of the drive it booted from and hands its flattened device tree (FDT) to Stage-1 in x0.
 * Stage-1 records that FDT's address in the Apple device tree (/chosen "firmware-fdt" =
 * <u64 pa, u64 size>, pectin_pack). This module reads two facts from it:
 *
 *   1. /chosen "bootargs": the firmware copies cmdline.txt from that same boot partition into it.
 *      The installer writes `root=PARTUUID=<GPT unique partition GUID>` there, naming the macOS
 *      partition of the same drive. When present it is installed as /chosen "root-matching"
 *      ({IOProviderClass=IOMedia, IOPropertyMatch={UUID=<GUID>}}), which XNU's IOFindBSDRoot
 *      evaluates before rd=, so root is chosen by GPT identity instead of BSD unit order.
 *   2. /chosen/bootloader "boot-mode" (Raspberry Pi BOOT_ORDER codes: 1 SD, 4 USB-MSD, 6 NVMe):
 *      defer microSD publication on USB and NVMe boots, even if the card is a clone.
 *
 * Nothing here depends on partition or volume names.
 */

#include <stddef.h>
#include <stdint.h>

namespace pectin::xhci::host { struct Tuning; }

namespace pectin::bootdev {
extern "C" {
unsigned pectin_boot_usb_interrupts(xhci::host::Tuning (&tuning)[2]) noexcept;
bool pectin_boot_pcie1_msi() noexcept;
uint32_t pectin_boot_pcie1_speed() noexcept;
bool pectin_boot_ethernet_interrupt() noexcept;
bool pectin_boot_ethernet_mac(uint8_t out_mac[6]) noexcept;
const char *pectin_boot_hdmi_audio(uint32_t port, uint32_t channel, uint32_t &dma_request) noexcept;
const uint8_t *pectin_boot_gpt_uuid() noexcept;
bool pectin_boot_publish_sd(bool has_apfs, bool holds_recorded_root) noexcept;
}
} // namespace pectin::bootdev
