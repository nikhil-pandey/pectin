#pragma once
#include <stdint.h>

// Shared by the CSI sensor buses and the 40-pin header.
namespace pectin::i2c {
inline constexpr uint32_t kDwIcCon            = 0x00u;
inline constexpr uint32_t kDwIcTar            = 0x04u;
inline constexpr uint32_t kDwIcDataCmd        = 0x10u;
inline constexpr uint32_t kDwIcSsSclHcnt      = 0x14u;
inline constexpr uint32_t kDwIcSsSclLcnt      = 0x18u;
inline constexpr uint32_t kDwIcFsSclHcnt      = 0x1cu;
inline constexpr uint32_t kDwIcFsSclLcnt      = 0x20u;
inline constexpr uint32_t kDwIcIntrStat       = 0x2cu;
inline constexpr uint32_t kDwIcIntrMask       = 0x30u;
inline constexpr uint32_t kDwIcRawIntrStat    = 0x34u;
inline constexpr uint32_t kDwIcRxTl           = 0x38u;
inline constexpr uint32_t kDwIcTxTl           = 0x3cu;
inline constexpr uint32_t kDwIcClrIntr        = 0x40u;
inline constexpr uint32_t kDwIcClrTxAbrt      = 0x54u;
inline constexpr uint32_t kDwIcEnable         = 0x6cu;
inline constexpr uint32_t kDwIcStatus         = 0x70u;
inline constexpr uint32_t kDwIcTxflr          = 0x74u;
inline constexpr uint32_t kDwIcRxflr          = 0x78u;
inline constexpr uint32_t kDwIcSdaHold        = 0x7cu;
inline constexpr uint32_t kDwIcTxAbrtSource   = 0x80u;
inline constexpr uint32_t kDwIcEnableStatus   = 0x9cu;
inline constexpr uint32_t kDwIcFsSpklen       = 0xa0u;

/* DW_IC_CON bits */
inline constexpr uint32_t kDwConMaster        = 1u << 0;
inline constexpr uint32_t kDwConSpeedStd      = 1u << 1; /* 100 kHz */
inline constexpr uint32_t kDwConSpeedFast     = 2u << 1; /* 400 kHz */
inline constexpr uint32_t kDwConRestartEn     = 1u << 5;
inline constexpr uint32_t kDwConSlaveDisable  = 1u << 6;

/* DW_IC_DATA_CMD bits */
inline constexpr uint32_t kDwCmdRead          = 1u << 8;
inline constexpr uint32_t kDwCmdStop          = 1u << 9;
inline constexpr uint32_t kDwCmdRestart       = 1u << 10;

/* DW_IC_STATUS bits */
inline constexpr uint32_t kDwStatusActivity   = 1u << 0;
inline constexpr uint32_t kDwStatusTfnf       = 1u << 1; /* TX FIFO not full */
inline constexpr uint32_t kDwStatusTfe        = 1u << 2; /* TX FIFO empty */
inline constexpr uint32_t kDwStatusRfne       = 1u << 3; /* RX FIFO not empty */
inline constexpr uint32_t kDwStatusMstAct     = 1u << 5; /* Master FSM active */

/* DW_IC_RAW_INTR_STAT bits */
inline constexpr uint32_t kDwIntrRxFull       = 1u << 2;
inline constexpr uint32_t kDwIntrTxEmpty      = 1u << 4;
inline constexpr uint32_t kDwIntrTxAbrt       = 1u << 6;
inline constexpr uint32_t kDwIntrStopDet      = 1u << 9;

} // namespace pectin::i2c
