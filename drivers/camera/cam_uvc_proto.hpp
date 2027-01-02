#pragma once
/* USB 2.0 High-Speed UVC 1.1 wire and device state shared with the Rust camera driver. */

#include <stddef.h>
#include <stdint.h>

namespace pectin::cam::uvc {

inline constexpr uint8_t kUvcBulkInEpAddr = 0x81u;
inline constexpr uint32_t kUvcPayloadHdrLen = 12u;
inline constexpr uint8_t kUsbReqSetConfiguration = 0x09u;

/* USB 2.0 Standard Setup Packet (matches StandardUSB::DeviceRequest binary layout) */
struct __attribute__((packed)) UsbSetupPacket {
    uint8_t  bmRequestType;
    uint8_t  bRequest;
    uint16_t wValue;
    uint16_t wIndex;
    uint16_t wLength;
};
static_assert(sizeof(UsbSetupPacket) == 8u);

/* UVC 1.1 VideoStreaming Probe/Commit Control Payload (exact 26 bytes, UVC 1.1 Table 4-47) */
struct __attribute__((packed)) UvcStreamingControl {
    uint16_t bmHint;
    uint8_t  bFormatIndex;
    uint8_t  bFrameIndex;
    uint32_t dwFrameInterval;
    uint16_t wKeyFrameRate;
    uint16_t wPFrameRate;
    uint16_t wCompQuality;
    uint16_t wCompWindowSize;
    uint16_t wDelay;
    uint32_t dwMaxVideoFrameSize;
    uint32_t dwMaxPayloadTransferSize;
};
static_assert(sizeof(UvcStreamingControl) == 26u);

inline constexpr uint16_t kUvcVcTotalLen     = 13u + 18u + 12u + 9u;            /*  52 bytes */
inline constexpr uint16_t kUvcVsTotalLen     = 14u + 27u + 30u + 30u + 6u;      /* 107 bytes */
inline constexpr uint16_t kUvcConfigTotalLen = 9u + 8u + 9u + kUvcVcTotalLen +
                                               9u + kUvcVsTotalLen + 7u;        /* 201 bytes */

struct UvcDescriptorSet {
    uint8_t device[18];
    uint8_t qualifier[10];
    uint8_t config[kUvcConfigTotalLen];
};

enum class Ep0Result : uint32_t {
    Ok = 0,
    Stall = 1,
};

struct UvcControlSideEffects {
    bool commit_changed = false;
    uint8_t committed_frame_index = 1u;
    bool exposure_changed = false;
    uint32_t exposure_100us = 166u;
    bool ae_mode_changed = false;
    bool ae_auto = true;
    bool gain_changed = false;
    uint16_t gain_x100 = 100u;
    uint32_t exposure_lines = 0u;
    uint32_t gain_x256 = 0u;
};

struct UvcDeviceState {
    uint32_t cam_port = 0u;
    UvcDescriptorSet desc{};
    const char *product_str = "Raspberry Pi Camera";
    const char *serial_str = "PI5-CAM0";
    uint8_t configuration = 0u;
    uint8_t vs_alt_setting = 0u;
    uint8_t last_error_code = 0u;

    /* Streaming probe & commit controls */
    UvcStreamingControl probe{};
    UvcStreamingControl commit{};
    bool committed = false;

    /* VideoControl camera/processing unit controls */
    uint8_t  ae_mode = 0x02u;          /* 0x02 = Auto, 0x01 = Manual */
    uint32_t exposure_100us = 166u;    /* 16.6 ms default (~1/60s), range [1..330] */
    int16_t  brightness = 0;           /* [-64..+64] Y-offset */
    uint16_t gain_x100 = 100u;         /* [100..1067] -> 1.00x..10.67x */

    void init(uint32_t port, const char *prod, const char *ser) noexcept;
    Ep0Result handle_ep0(const UsbSetupPacket &, uint8_t *, uint32_t,
                         uint32_t &, UvcControlSideEffects &) noexcept;
};

struct UvcPayloadFramer {
    uint8_t  fid = 0u;
    uint32_t frame_offset = 0u;
    uint32_t cur_pts = 0u;
    uint16_t sof_counter = 0u;
    uint64_t frames_sent = 0ULL;

    void reset() noexcept {
        fid = 0u;
        frame_offset = 0u;
        cur_pts = 0u;
        sof_counter = 0u;
        frames_sent = 0ULL;
    }
};

struct IspStats {
    uint32_t mean_r = 0u;
    uint32_t mean_g = 0u;
    uint32_t mean_b = 0u;
    uint32_t mean_y = 0u;
    uint32_t samples = 0u;
};

struct AeAwbController {
    uint32_t exposure_lines = 880u; /* ~16.6 ms at IMX219 VTS=1763 */
    uint32_t gain_x256 = 256u;      /* 1.0x */
    uint32_t r_gain_x256 = 256u;    /* AWB red gain (8.8 fixed point) */
    uint32_t b_gain_x256 = 256u;    /* AWB blue gain (8.8 fixed point) */
    uint32_t frame_count = 0u;
    bool     ae_enabled = true;
};

}  // namespace pectin::cam::uvc

#include "../../crates/driver-camera/native/uvc.hpp"
