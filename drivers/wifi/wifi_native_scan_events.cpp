#include "wifi_native_scan_worker.hpp"
#if defined(PECTIN_RUST_WIFI)
#include "apple_wcl.hpp"
#endif

namespace pectin::wifi::native {

void ScanEvents::report(const ScanBss &bss) noexcept {
    if (completed_ || !post_) return;
    const auto bytes = write_wcl_beacon(bss, storage_, sizeof(storage_));
    if (bytes) post_(context_, kWclBeacon, {storage_, bytes});
}

void ScanEvents::complete(uint32_t status) noexcept {
#if defined(PECTIN_RUST_WIFI)
    if (!post_ || !pectin_wifi_scan_complete(&completed_, status, storage_)) return;
#else
    if (completed_ || !post_) return;
    completed_ = true;
    store_le32(storage_, status);
#endif
    post_(context_, kWclScanDone, {storage_, sizeof(status)});
}

} // namespace pectin::wifi::native
