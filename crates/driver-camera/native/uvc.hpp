#pragma once

// Included by cam_uvc_proto.hpp after its wire layouts.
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
static_assert(sizeof(UvcControlSideEffects) == 24 && alignof(UvcControlSideEffects) == 4);
static_assert(offsetof(UvcControlSideEffects, commit_changed) == 0);
static_assert(offsetof(UvcControlSideEffects, committed_frame_index) == 1);
static_assert(offsetof(UvcControlSideEffects, exposure_changed) == 2 && offsetof(UvcControlSideEffects, exposure_100us) == 4);
static_assert(offsetof(UvcControlSideEffects, ae_mode_changed) == 8 && offsetof(UvcControlSideEffects, ae_auto) == 9);
static_assert(offsetof(UvcControlSideEffects, gain_changed) == 10 && offsetof(UvcControlSideEffects, gain_x100) == 12);
static_assert(offsetof(UvcControlSideEffects, exposure_lines) == 16 && offsetof(UvcControlSideEffects, gain_x256) == 20);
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

struct UvcStream {
    uint32_t width, height, frame_bytes;
    bool half_res, start_capture;
};
static_assert(sizeof(UvcStream) == 16 && alignof(UvcStream) == 4);
static_assert(offsetof(UvcStream, width) == 0 && offsetof(UvcStream, height) == 4);
static_assert(offsetof(UvcStream, frame_bytes) == 8 && offsetof(UvcStream, half_res) == 12);
static_assert(offsetof(UvcStream, start_capture) == 13);

enum class PumpNext : uint32_t { Stop = 0, Wait = 1, Produce = 2, Continue = 3 };
enum class UvcConversion : uint32_t { Bars = 0, Full = 1, Half = 2 };
struct UvcFramePlan {
    uint64_t deadline_us;
    uint32_t width, height;
    UvcConversion conversion;
};
struct UvcCapture {
    const uint8_t *data;
    uint64_t sequence;
    uint32_t stride, width, height;
};
struct UvcChanges {
    uint32_t exposure, gain;
    bool set_exposure, set_gain;
};

static_assert(sizeof(PumpNext) == 4 && sizeof(UvcConversion) == 4);
static_assert(sizeof(UvcFramePlan) == 24 && alignof(UvcFramePlan) == 8);
static_assert(offsetof(UvcFramePlan, deadline_us) == 0 && offsetof(UvcFramePlan, width) == 8);
static_assert(offsetof(UvcFramePlan, height) == 12 && offsetof(UvcFramePlan, conversion) == 16);
static_assert(sizeof(UvcCapture) == 32 && alignof(UvcCapture) == 8);
static_assert(offsetof(UvcCapture, data) == 0 && offsetof(UvcCapture, sequence) == 8);
static_assert(offsetof(UvcCapture, stride) == 16 && offsetof(UvcCapture, width) == 20);
static_assert(offsetof(UvcCapture, height) == 24);
static_assert(sizeof(UvcChanges) == 12 && alignof(UvcChanges) == 4);
static_assert(offsetof(UvcChanges, exposure) == 0 && offsetof(UvcChanges, gain) == 4);
static_assert(offsetof(UvcChanges, set_exposure) == 8 && offsetof(UvcChanges, set_gain) == 9);

extern "C" {
void pectin_camera_uvc_init(UvcDeviceState *, uint32_t, const char *, const char *) noexcept;
Ep0Result pectin_camera_ep0(UvcDeviceState *, const UsbSetupPacket *, uint8_t *, uint32_t,
                           uint32_t *, UvcControlSideEffects *) noexcept;
UvcStream pectin_camera_start_stream(uint8_t, bool, bool, UvcPayloadFramer *, AeAwbController *,
                                      uint64_t *, uint64_t *) noexcept;
PumpNext pectin_camera_next(const UvcPayloadFramer *, bool, uint32_t) noexcept;
UvcFramePlan pectin_camera_plan(uint32_t, uint32_t, bool, bool, uint64_t, uint64_t (*)(), void (*)(uint32_t)) noexcept;
bool pectin_camera_convert(const UvcFramePlan *, const UvcCapture *, uint64_t, uint8_t *,
                           uint32_t, uint32_t, int32_t, IspStats *) noexcept;
UvcChanges pectin_camera_publish(const UvcFramePlan *, AeAwbController *, const IspStats *, uint64_t,
                                 uint64_t *, uint32_t *, bool, uint8_t *) noexcept;
uint32_t pectin_camera_bulk(UvcPayloadFramer *, const uint8_t *, uint32_t, uint8_t *, uint32_t,
                            uint32_t, uint64_t, uint64_t, bool *) noexcept;
}

inline void UvcDeviceState::init(uint32_t port, const char *prod, const char *ser) noexcept {
    pectin_camera_uvc_init(this, port, prod, ser);
}

inline Ep0Result UvcDeviceState::handle_ep0(const UsbSetupPacket &setup, uint8_t *data, uint32_t cap,
                                            uint32_t &length, UvcControlSideEffects &effects) noexcept {
    return pectin_camera_ep0(this, &setup, data, cap, &length, &effects);
}

} // namespace pectin::cam::uvc
