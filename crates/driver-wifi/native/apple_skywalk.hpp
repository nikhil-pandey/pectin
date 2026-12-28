#pragma once

namespace pectin::wifi::native {

static_assert(kStationFrameMax == 1514);

// Skywalk retains all mapped memory. Only the buffer dimensions cross the ABI.
extern "C" bool pectin_wifi_skywalk_frame(size_t bytes) noexcept;
extern "C" bool pectin_wifi_skywalk_fragment(unsigned length, unsigned offset,
                                            unsigned capacity, unsigned copied) noexcept;

} // namespace pectin::wifi::native
