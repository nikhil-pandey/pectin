#pragma once

#include <stdint.h>

namespace pectin::nvme {

struct SmartHealth {
    bool valid;
    uint8_t critical_warning;
    uint16_t temperature_k;
    uint8_t avail_spare;
    uint8_t avail_spare_thresh;
    uint8_t pct_used;
    uint64_t data_units_read;
    uint64_t data_units_written;
    uint64_t power_cycles;
    uint64_t power_on_hours;
    uint64_t media_errors;
};

struct ControllerInfo {
    bool online;
    uint8_t pcie_gen;
    uint8_t pcie_width;
    uint8_t revision_id;
    uint16_t vendor_id;
    uint16_t device_id;
    uint16_t subsys_vendor_id;
    uint16_t subsys_id;
    uint16_t link_status;
    uint32_t nvme_version;
    uint32_t sector_bytes;
    uint64_t total_blocks;
    uint32_t max_transfer_bytes;
    uint32_t hmpre_pages;
    uint32_t hmmin_pages;
    uint32_t hmminds_pages;
    uint16_t hmmaxd;
    uint64_t hmb_bytes;
    uint32_t rtd3e_us;
    bool supports_trim;
    bool supports_vwc;
    char model[41];
    char serial[21];
    char firmware[9];
    SmartHealth smart;
};

} // namespace pectin::nvme
