#include "wifi_native_skywalk.hpp"
#include "cyw43455_link.hpp"

namespace pectin::wifi::native {

PacketTransmission transmit_skywalk_packet(ControlLink &radio, IOSkywalkTxCompletionQueue &queue,
                                           IOSkywalkPacket &packet, AccessCategory category) noexcept {
    struct Route { ControlLink &radio; AccessCategory category; } route{radio, category};
    const auto send = [](void *context, ByteView frame) noexcept {
        const auto &to = *static_cast<const Route *>(context);
        const auto status = to.radio.send_data(frame, to.category);
        if (status == ControlLink::Tx::Blocked) return PacketTransmission::Retry;
        return status == ControlLink::Tx::Sent ? PacketTransmission::Sent : PacketTransmission::Dropped;
    };
    return transmit_skywalk_packet(queue, packet, send, &route);
}

} // namespace pectin::wifi::native
