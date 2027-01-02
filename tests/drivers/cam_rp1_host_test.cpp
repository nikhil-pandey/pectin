// Native UVC pointer and packed USB record checks. Sensor and receiver
// cases live in crates/driver-camera/src/sensor/tests.rs.
#include "../../drivers/camera/cam_uvc_proto.hpp"

#include <assert.h>
#include <cstring>
#include <vector>

namespace {

using namespace pectin::cam::uvc;

// Exercise the native pointer and geometry guards and the packed capture
// record used by the UVC pump. Six half-resolution patches are checked in Rust.
void test_capture_buffers() {
    IspStats stats{};
    uint8_t half_output[16 * 4]{};
    uint8_t raw[64 * 8]{};
    UvcFramePlan half{0, 8, 4, UvcConversion::Half};
    UvcCapture invalid{nullptr, 1, 64, 16, 8};
    assert(!pectin_camera_convert(&half, &invalid, 0, half_output, 256, 256, 0, &stats));
    half.width = 3;
    invalid.data = raw;
    invalid.width = 6;
    assert(!pectin_camera_convert(&half, &invalid, 0, half_output, 256, 256, 0, &stats));

    // Full-resolution 64x32 mid-gray RAW10, padded to 128 bytes per row.
    constexpr uint32_t width = 64, height = 32, stride = 128;
    std::vector<uint8_t> patch(stride * height);
    for (size_t y = 0; y < height; ++y) {
        for (size_t group = 0; group < width / 4; ++group)
            std::memset(&patch[y * stride + group * 5], 100, 4);
    }
    std::vector<uint8_t> yuy2(width * height * 2);
    const UvcFramePlan plan{0, width, height, UvcConversion::Full};
    const UvcCapture capture{patch.data(), 1, stride, width, height};
    assert(pectin_camera_convert(&plan, &capture, 0, yuy2.data(), 256, 256, 16, &stats));
    assert(stats.samples > 0u);
    assert(stats.mean_r == 100u && stats.mean_g == 100u && stats.mean_b == 100u);
    // BT.601 studio-range luma for RGB(100,100,100) is 102 before brightness.
    assert(stats.mean_y == 118u && yuy2[0] == 118u);
    assert(yuy2[1] == 128u && yuy2[3] == 128u);
}

// Exercise the installed descriptors, native string pointers and packed
// probe/commit exchange. The complete EP0 state machine runs directly in Rust.
void test_usb_records() {
    UvcDeviceState dev{}, second{};
    dev.init(0u, "Raspberry Pi Camera (CAM0)", "PI5-CAM0-CSI");
    second.init(1u, "Raspberry Pi Camera (CAM1)", "PI5-CAM1-CSI");
    assert(dev.desc.device[10] == 1 && dev.desc.device[11] == 0xc0);
    assert(second.desc.device[10] == 2 && second.desc.device[11] == 0xc0);

    uint8_t buf[256]{};
    uint32_t out_len = 0;
    UvcControlSideEffects fx{};
    for (uint8_t index = 0; index <= 3; ++index) {
        const UsbSetupPacket setup{0x80, 6, static_cast<uint16_t>(0x0300 | index), 0x0409, 64};
        assert(dev.handle_ep0(setup, buf, sizeof(buf), out_len, fx) == Ep0Result::Ok && out_len >= 4);
        assert(buf[0] == out_len && buf[1] == 3);
    }
    UvcStreamingControl control{};
    control.bFormatIndex = 1;
    control.bFrameIndex = 2;
    control.dwFrameInterval = 333333;
    std::memcpy(buf, &control, sizeof(control));
    const UsbSetupPacket probe{0x21, 1, 0x0100, 1, 26};
    assert(dev.handle_ep0(probe, buf, sizeof(buf), out_len, fx) == Ep0Result::Ok && !fx.commit_changed);
    const UsbSetupPacket read{0xa1, 0x81, 0x0100, 1, 26};
    assert(dev.handle_ep0(read, buf, sizeof(buf), out_len, fx) == Ep0Result::Ok && out_len == 26);
    UvcStreamingControl reply{};
    std::memcpy(&reply, buf, sizeof(reply));
    assert(reply.bFrameIndex == 2 && reply.dwMaxVideoFrameSize == 640 * 360 * 2);

    control.bFrameIndex = 1;
    std::memcpy(buf, &control, sizeof(control));
    const UsbSetupPacket commit{0x21, 1, 0x0200, 1, 26};
    assert(dev.handle_ep0(commit, buf, sizeof(buf), out_len, fx) == Ep0Result::Ok);
    assert(fx.commit_changed && fx.committed_frame_index == 1 && dev.committed);

    const UsbSetupPacket invalid{0xa1, 0x81, 0x3f00, 0x0200, 2};
    assert(dev.handle_ep0(invalid, buf, sizeof(buf), out_len, fx) == Ep0Result::Stall);
    assert(dev.last_error_code != 0);
}

} // namespace

int main() {
    test_capture_buffers();
    test_usb_records();
    return 0;
}
