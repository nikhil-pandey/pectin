#pragma once

// Included by cam_uvc_proto.hpp after its wire layouts and static descriptor tree.
namespace pectin::cam::uvc {

static_assert(alignof(UsbSetupPacket) == 1 && alignof(UvcStreamingControl) == 1);
static_assert(offsetof(UsbSetupPacket, bmRequestType) == 0 && offsetof(UsbSetupPacket, bRequest) == 1);
static_assert(offsetof(UsbSetupPacket, wValue) == 2 && offsetof(UsbSetupPacket, wIndex) == 4);
static_assert(offsetof(UsbSetupPacket, wLength) == 6);
static_assert(offsetof(UvcStreamingControl, bFormatIndex) == 2 && offsetof(UvcStreamingControl, bFrameIndex) == 3);
static_assert(offsetof(UvcStreamingControl, dwFrameInterval) == 4 && offsetof(UvcStreamingControl, wDelay) == 16);
static_assert(offsetof(UvcStreamingControl, dwMaxVideoFrameSize) == 18);
static_assert(offsetof(UvcStreamingControl, dwMaxPayloadTransferSize) == 22);
static_assert(sizeof(UvcDescriptorSet) == 229 && alignof(UvcDescriptorSet) == 1);
static_assert(offsetof(UvcDescriptorSet, device) == 0 && offsetof(UvcDescriptorSet, qualifier) == 18);
static_assert(offsetof(UvcDescriptorSet, config) == 28);
static_assert(sizeof(UvcDeviceState) == 328 && alignof(UvcDeviceState) == 8);
static_assert(offsetof(UvcDeviceState, cam_port) == 0 && offsetof(UvcDeviceState, desc) == 4);
static_assert(offsetof(UvcDeviceState, product_str) == 240 && offsetof(UvcDeviceState, serial_str) == 248);
static_assert(offsetof(UvcDeviceState, configuration) == 256 && offsetof(UvcDeviceState, vs_alt_setting) == 257);
static_assert(offsetof(UvcDeviceState, last_error_code) == 258 && offsetof(UvcDeviceState, probe) == 259);
static_assert(offsetof(UvcDeviceState, commit) == 285 && offsetof(UvcDeviceState, committed) == 311);
static_assert(offsetof(UvcDeviceState, ae_mode) == 312 && offsetof(UvcDeviceState, exposure_100us) == 316);
static_assert(offsetof(UvcDeviceState, brightness) == 320 && offsetof(UvcDeviceState, gain_x100) == 322);
static_assert(sizeof(UvcControlSideEffects) == 16 && alignof(UvcControlSideEffects) == 4);
static_assert(offsetof(UvcControlSideEffects, commit_changed) == 0);
static_assert(offsetof(UvcControlSideEffects, committed_frame_index) == 1);
static_assert(offsetof(UvcControlSideEffects, exposure_changed) == 2 && offsetof(UvcControlSideEffects, exposure_100us) == 4);
static_assert(offsetof(UvcControlSideEffects, ae_mode_changed) == 8 && offsetof(UvcControlSideEffects, ae_auto) == 9);
static_assert(offsetof(UvcControlSideEffects, gain_changed) == 10 && offsetof(UvcControlSideEffects, gain_x100) == 12);
static_assert(sizeof(UvcPayloadFramer) == 24 && alignof(UvcPayloadFramer) == 8);
static_assert(offsetof(UvcPayloadFramer, fid) == 0 && offsetof(UvcPayloadFramer, frame_offset) == 4);
static_assert(offsetof(UvcPayloadFramer, cur_pts) == 8 && offsetof(UvcPayloadFramer, sof_counter) == 12);
static_assert(offsetof(UvcPayloadFramer, frames_sent) == 16);
static_assert(sizeof(IspStats) == 20 && alignof(IspStats) == 4);
static_assert(offsetof(IspStats, mean_r) == 0 && offsetof(IspStats, mean_g) == 4);
static_assert(offsetof(IspStats, mean_b) == 8 && offsetof(IspStats, mean_y) == 12);
static_assert(offsetof(IspStats, samples) == 16);
static_assert(sizeof(AeAwbController) == 24 && alignof(AeAwbController) == 4);
static_assert(offsetof(AeAwbController, exposure_lines) == 0 && offsetof(AeAwbController, gain_x256) == 4);
static_assert(offsetof(AeAwbController, r_gain_x256) == 8 && offsetof(AeAwbController, b_gain_x256) == 12);
static_assert(offsetof(AeAwbController, frame_count) == 16 && offsetof(AeAwbController, ae_enabled) == 20);

extern "C" {
uint32_t pectin_camera_string(const char *, uint8_t *, uint32_t) noexcept;
void pectin_camera_uvc_init(UvcDeviceState *) noexcept;
Ep0Result pectin_camera_ep0(UvcDeviceState *, const UsbSetupPacket *, uint8_t *, uint32_t,
                           uint32_t *, UvcControlSideEffects *) noexcept;
uint32_t pectin_camera_bulk(UvcPayloadFramer *, const uint8_t *, uint32_t, uint8_t *, uint32_t,
                            uint32_t, uint16_t, bool *) noexcept;
void pectin_camera_ae_reset(AeAwbController *, uint16_t) noexcept;
bool pectin_camera_ae_update(AeAwbController *, const IspStats *, uint16_t, bool *, bool *) noexcept;
uint32_t pectin_camera_exposure_lines(uint32_t, uint16_t) noexcept;
uint32_t pectin_camera_gain_x256(uint16_t) noexcept;
bool pectin_camera_yuy2(const uint8_t *, uint32_t, uint32_t, uint32_t, uint8_t *, uint32_t,
                        uint32_t, uint32_t, int32_t, IspStats *) noexcept;
void pectin_camera_colorbars(uint8_t *, uint32_t, uint32_t, uint32_t) noexcept;
}

inline uint32_t build_usb_string_desc(const char *ascii, uint8_t *output, uint32_t cap) noexcept {
    return pectin_camera_string(ascii, output, cap);
}
inline void UvcDeviceState::init_controls() noexcept { pectin_camera_uvc_init(this); }

inline Ep0Result UvcDeviceState::handle_ep0(const UsbSetupPacket &setup, uint8_t *data, uint32_t cap,
                                            uint32_t &length, UvcControlSideEffects &effects) noexcept {
    return pectin_camera_ep0(this, &setup, data, cap, &length, &effects);
}

inline uint32_t UvcPayloadFramer::fill_bulk_packet(const uint8_t *frame, uint32_t size, uint8_t *dst,
                                                   uint32_t cap, uint32_t clock, uint16_t sof, bool &done) noexcept {
    return pectin_camera_bulk(this, frame, size, dst, cap, clock, sof, &done);
}

inline void AeAwbController::reset(uint16_t vts) noexcept { pectin_camera_ae_reset(this, vts); }
inline bool AeAwbController::update(const IspStats &stats, uint16_t vts, bool &exp, bool &gain) noexcept {
    return pectin_camera_ae_update(this, &stats, vts, &exp, &gain);
}
inline uint32_t uvc_exposure_100us_to_lines(uint32_t exposure, uint16_t vts = 1763) noexcept {
    return pectin_camera_exposure_lines(exposure, vts);
}
inline bool debayer_rggb10_packed_to_yuy2_isp(const uint8_t *raw, uint32_t stride, uint32_t w, uint32_t h,
                                              uint8_t *output, uint32_t pitch, uint32_t red, uint32_t blue,
                                              int32_t brightness, IspStats &stats) noexcept {
    return pectin_camera_yuy2(raw, stride, w, h, output, pitch, red, blue, brightness, &stats);
}
inline void fill_yuy2_colorbars(uint8_t *dst, uint32_t w, uint32_t h, uint32_t frame) noexcept {
    pectin_camera_colorbars(dst, w, h, frame);
}
} // namespace pectin::cam::uvc
