#include "vc_mailbox.hpp"
#include "eth_rp1_macb.hpp"
#include "../../crates/kernel-keystore/native/identity.hpp"
#include "../../crates/platform-mailbox-channel/native/channel.hpp"

namespace pectin::keystore {
const BoardKeys &init() noexcept {
    return *pectin_keystore_init(&mbox::pectin_mailbox_channel, &mbox::pectin_mailbox_channel.revision, eth::get_mac_address);
}
} // namespace pectin::keystore
