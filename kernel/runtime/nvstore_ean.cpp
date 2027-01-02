/* Persistent EAN / xART key store (`PectinNVStoreEAN`) for Raspberry Pi 5.
 *
 * On-disk layout of the keystore partition (all offsets in 4 KiB pages from the partition start):
 *   page 0, 1      metadata copies A and B (MetaPage in kernel-keystore, CRC32-protected)
 *   page 2 + 36*s  data slot s (s = 0..5), 144 KiB each (xART save() caps an image at 140 KiB)
 *   rest           spare
 *
 * Commit protocol (every eanWrite / eanSwap / eanErase):
 *   1. eanWrite only: write the image to a slot that NEITHER metadata copy references, then
 *      SYNCHRONIZE CACHE. A crash here leaves both metadata copies (and their data) intact.
 *   2. Write the new metadata (generation = newest + 1) over the OLDER metadata copy, then
 *      SYNCHRONIZE CACHE. A torn metadata page fails its CRC and the other copy is used.
 *   3. Only after both steps succeeded is the RAM state updated; on any I/O error the caller gets
 *      kIOReturnIOError, the RAM state stays at the last committed state and the store stops
 *      writing for the rest of the boot (it never guesses what landed on the disk).
 * At load, the newest metadata copy whose images all pass their CRC32 wins; otherwise the other.
 */

#include "nvstore_ean.hpp"
#include "../../crates/kernel-keystore/native/identity.hpp"
#include "../../crates/kernel-keystore/native/nvstore.hpp"

#include "boot_device.hpp"
#include "platform.hpp"
/* Kernelcache addresses resolved from the reference kernelcache by kernel/interfaces/build.py
 * (nvstore_kpi_addrs.ld). */
extern "C" {
extern const uint8_t kpi_nv_gMetaClass_AppleNVMeEAN[]; /* AppleNVMeEAN::gMetaClass */
}

namespace pectin::nvstore {

namespace {

inline constexpr uint32_t kPageSize = 4096u;
inline constexpr uint32_t kEanInstanceSize = 0x100u; /* >= sizeof(AppleNVMeEAN) (200) */

inline constexpr uint64_t kEntryWaitUs = 30ULL * 1000000ULL;
inline constexpr uint32_t kDefaultStoreWaitSec = 45u;

enum class Mode : uint32_t { Undecided = 0, Persistent = 1, Volatile = 2 };
static_assert(uint32_t(Mode::Persistent) == 1 && uint32_t(Mode::Volatile) == 2);

struct State {
    uint32_t mode; /* Mode, accessed atomically */
    bool entry_seen;
    bool identity_ok;
    bool failed; /* persistent store hit an I/O error: no more disk writes this boot */
    bool service_registered;
    bool rebind;
    bool disabled;
    uint32_t store_wait_sec;
    uint64_t entry_usec;
    uint8_t key_check[16];
    /* persistent backend */
    uint64_t root_media_id; /* registry ID of the startup IOMedia the store was verified on */
    char root_label[64];    /* how that IOMedia was selected (rd= name or PARTUUID=...) */
};

State g_st;
IOLock *g_lock_storage = nullptr;
bool g_probe_started = false;

/* ---------------------------------------------------------------------------------------- */
/* Locking and mode decisions.                                                               */

IOLock *store_lock() noexcept {
    IOLock *lk = __atomic_load_n(&g_lock_storage, __ATOMIC_ACQUIRE);
    if (lk) return lk;
    IOLock *fresh = kpi_IOLockAlloc();
    if (!fresh) return nullptr;
    IOLock *expected = nullptr;
    if (!__atomic_compare_exchange_n(&g_lock_storage, &expected, fresh, false, __ATOMIC_ACQ_REL,
                                     __ATOMIC_ACQUIRE)) {
        kpi_IOLockFree(fresh);
        return expected;
    }
    return fresh;
}

inline Mode mode_now() noexcept { return static_cast<Mode>(__atomic_load_n(&g_st.mode, __ATOMIC_ACQUIRE)); }

/* Forward declaration: updated when the store mode is decided or the store fails. */
void publish_mode_property(Mode m) noexcept;

/* Caller holds the store lock. Only the first decision counts. */
void decide_locked(Mode m, const char *why) noexcept {
    if (mode_now() != Mode::Undecided) return;
    __atomic_store_n(&g_st.mode, static_cast<uint32_t>(m), __ATOMIC_RELEASE);
    publish_mode_property(m);
    if (IOLock *lk = store_lock()) kpi_IOLockWakeup(lk, &g_st.mode, false);
    klog("[pectin:nv] store mode: %s (%s)\n", m == Mode::Persistent ? "PERSISTENT" : "VOLATILE (RAM only)", why);
}

/* Caller holds the store lock. Later commits fail up front; user space sees persistent-readonly. */
void fail_store_locked() noexcept {
    g_st.failed = true;
    publish_mode_property(mode_now());
}

/* ---------------------------------------------------------------------------------------- */
/* Disk access (persistent mode only, caller holds the store lock).                          */

JournalIo g_journal{
    fail_store_locked, kpi_IOMallocData, kpi_IOFreeData, mem_copy, mem_zero,
    kpi_IOMemoryDescriptor_readBytes, kpi_IOMemoryDescriptor_writeBytes, {}, 0, 0,
};

/* ---------------------------------------------------------------------------------------- */
/* GPT probe of the startup disk.                                                             */

void probe_thread(void *) noexcept {
    Probe probe{};
    const uint64_t deadline = g_st.entry_usec + static_cast<uint64_t>(g_st.store_wait_sec) * 1000000ULL;
    const char *why = pectin_keystore_probe(&g_journal, &g_st.mode, deadline, &probe,
                                             &g_st.root_media_id, g_st.root_label);
    IOLock *lk = store_lock();
    if (!lk) return;
    platform::ScopedIoLock guard(lk);
    if (mode_now() != Mode::Undecided) return;
    if (why || !g_st.identity_ok) {
        decide_locked(Mode::Volatile, why ? why : "board identity unavailable (mailbox); not binding the store");
        return;
    }
    g_journal.disk = probe.disk;
    g_journal.first_lba = probe.first;
    g_journal.blocks_per_page = kPageSize / probe.disk.reference.block_size;
    bool persistent = false;
    why = pectin_keystore_open(&g_journal, g_st.key_check, g_st.rebind, &persistent);
    klog("[pectin:nv] startup keystore @ LBA %llu..%llu on %s %04x:%04x\n", probe.first, probe.last,
         probe.name, probe.disk.reference.vid, probe.disk.reference.pid);
    decide_locked(persistent ? Mode::Persistent : Mode::Volatile, why);
}

void start_probe_once() noexcept {
    if (mode_now() != Mode::Undecided || __atomic_exchange_n(&g_probe_started, true, __ATOMIC_ACQ_REL)) return;
    if (!kpi_IOCreateThread(probe_thread, nullptr)) {
        __atomic_store_n(&g_probe_started, false, __ATOMIC_RELEASE);
        klog("[pectin:nv] could not start the startup media probe thread\n");
    }
}

/* Blocks the calling (keystore) thread until the store mode is decided; bounded. */
void wait_decided() noexcept {
    if (mode_now() != Mode::Undecided) return;
    IOLock *lk = store_lock();
    if (!lk) return;
    platform::ScopedIoLock guard(lk);
    const uint64_t start = now_usec();
    bool logged = false;
    while (mode_now() == Mode::Undecided) {
        const uint64_t now = now_usec();
        const bool entry = __atomic_load_n(&g_st.entry_seen, __ATOMIC_ACQUIRE);
        const uint64_t limit = entry ? g_st.entry_usec + static_cast<uint64_t>(g_st.store_wait_sec) * 1000000ULL
                                     : start + kEntryWaitUs;
        if (now >= limit) {
            decide_locked(Mode::Volatile, entry ? "no verified startup keystore appeared in time"
                                                : "kext entry not reached in 30 s (keystore blocks bsd_init?)");
            return;
        }
        if (!logged) {
            logged = true;
            klog("[pectin:nv] keystore waiting for the keystore...\n");
        }
        uint64_t delta = 0u;
        kpi_nanoseconds_to_absolutetime((limit - now) * 1000ULL, &delta);
        kpi_IOLockSleepDeadline(lk, &g_st.mode, kpi_mach_absolute_time() + delta, 0u);
    }
}

/* ---------------------------------------------------------------------------------------- */
/* The AppleNVMeEAN service object.                                                          */

CustomMetaClass g_ean_meta;
uint64_t *g_ean_vptr = nullptr;
void *g_ean_obj = nullptr;

const OSMetaClass *ean_getMetaClass(const void *) noexcept { return g_ean_meta.as_meta(); }
OSObject *ean_alloc(const OSMetaClass *) noexcept { return nullptr; }
void ean_noop(void *) noexcept {}

bool g_ean_meta_ready = false;

/* The OSMetaClass must be registered inside a preModLoad/postModLoad window, during the early
 * single-threaded driver bring-up (Stage 1), like every other CustomMetaClass in this kext.
 * Registering it later (e.g. from xART's initialize_key) skips postModLoad's className ->
 * OSSymbol conversion; the raw C string is then dereferenced as an OSSymbol by later
 * OSMetaClass walkers (sandbox) and the kernel panics. */
bool ensure_ean_meta() noexcept {
    if (g_ean_meta_ready) return true;
    void *mod = kpi_OSMetaClass_preModLoad("com.apple.driver.FairPlayIOKit");
    const bool ok = g_ean_meta.init("PectinNVStoreEAN",
                                    reinterpret_cast<const OSMetaClass *>(kpi_nv_gMetaClass_AppleNVMeEAN),
                                    kEanInstanceSize, ean_alloc);
    if (mod) kpi_OSMetaClass_postModLoad(mod);
    g_ean_meta_ready = ok;
    return ok;
}

const char *mode_prop_str(Mode m) noexcept {
    switch (m) {
    case Mode::Persistent: return g_st.failed ? "persistent-readonly" : "persistent";
    case Mode::Volatile:   return "volatile";
    case Mode::Undecided:  return "pending";
    }
    return "pending";
}

void publish_mode_property(Mode m) noexcept {
    if (void *svc = __atomic_load_n(&g_ean_obj, __ATOMIC_ACQUIRE)) {
        kpi_IORegistryEntry_setPropStr(svc, "PectinNVMode", mode_prop_str(m));
    }
}

bool register_ean_service() noexcept {
    if (g_st.service_registered) return true;
    if (!g_ean_meta_ready) {
        klog("[pectin:nv] ERROR: PectinNVStoreEAN metaclass was not registered at init\n");
        return false;
    }
    g_ean_vptr = clone_vtable(kpi_vtable_IOService, kpi::kVtableSlotsIOService);
    void *obj = kpi_IOMallocData(kEanInstanceSize);
    IOService *resources = kpi_IOService_getResourceService();
    if (!g_ean_vptr || !obj || !resources) return false;
    set_vslot(g_ean_vptr, kpi::kSlotDtorD1, ean_noop);
    set_vslot(g_ean_vptr, kpi::kSlotDtorD0, ean_noop);
    set_vslot(g_ean_vptr, kpi::kSlotFree, ean_noop);
    set_vslot(g_ean_vptr, kpi::kSlotGetMetaClass, ean_getMetaClass);
    mem_zero(obj, kEanInstanceSize);
    auto *svc = static_cast<IOService *>(obj);
    kpi_IOService_ctor(svc, g_ean_meta.as_meta());
    install_vptr(svc, g_ean_vptr);
    kpi_OSMetaClass_instanceConstructed(g_ean_meta.as_meta());
    if (!kpi_IOService_init(svc, nullptr)) return false;
    kpi_IORegistryEntry_setName(svc, "PectinNVStoreEAN", nullptr);
    kpi_IORegistryEntry_setPropStr(svc, "IOClass", "PectinNVStoreEAN");
    __atomic_store_n(&g_ean_obj, obj, __ATOMIC_RELEASE);
    publish_mode_property(mode_now());
    if (!kpi_IOService_attach(svc, resources)) return false;
    kpi_IOService_start(svc, resources);
    kpi_IOService_registerService(svc, 0u);
    g_st.service_registered = true;
    return true;
}

}  // namespace

void init() noexcept {
    IOLock *lk = store_lock();
    if (!lk) {
        klog("[pectin:nv] no lock; store disabled\n");
        return;
    }
    /* Register the service class now, inside the early preModLoad window (see ensure_ean_meta). */
    if (!ensure_ean_meta()) {
        klog("[pectin:nv] ERROR: could not register the PectinNVStoreEAN metaclass\n");
    }
    int disabled = 1;
    const bool have_flag = kpi_PE_parse_boot_argn("pectin_nv", &disabled, sizeof(disabled));
    int rebind = 0;
    (void)kpi_PE_parse_boot_argn("pectin_nv_rebind", &rebind, sizeof(rebind));
    int wait_sec = static_cast<int>(kDefaultStoreWaitSec);
    (void)kpi_PE_parse_boot_argn("pectin_nv_wait", &wait_sec, sizeof(wait_sec));
    if (wait_sec < 5) wait_sec = 5;
    if (wait_sec > 600) wait_sec = 600;

    const auto &keys = keystore::init();
    const bool id_ok = (keys.source != keystore::UidSource::Unavailable);

    {
        platform::ScopedIoLock guard(lk);
        g_st.rebind = (rebind == 1);
        g_st.store_wait_sec = static_cast<uint32_t>(wait_sec);
        g_st.disabled = have_flag && disabled == 0;
        if (id_ok) {
            mem_copy(g_st.key_check, keys.key_check, sizeof(g_st.key_check));
            g_st.identity_ok = true;
        }
        g_st.entry_usec = now_usec();
        __atomic_store_n(&g_st.entry_seen, true, __ATOMIC_RELEASE);
        kpi_IOLockWakeup(lk, &g_st.mode, false);
        klog("[pectin:nv] init: identity %s (uid=%s rev=%08x), wait %us%s%s\n",
             id_ok ? "ok" : "UNAVAILABLE", keystore::uid_source_name(keys.source), keys.board_rev,
             g_st.store_wait_sec, g_st.rebind ? ", rebind" : "", g_st.disabled ? ", disabled" : "");
        if (g_st.disabled) {
            decide_locked(Mode::Volatile, "pectin_nv=0");
        }
    }
    if (!register_ean_service()) {
        klog("[pectin:nv] ERROR: could not register the AppleNVMeEAN service\n");
    }
    if (g_st.disabled) return;
    // Apple's USB stack signals no attachment here, so watch for the startup media instead.
    if (bootdev::booted_from_usb()) start_probe_once();
}

void on_startup_disk_attached() noexcept { start_probe_once(); }

void verify_root(uint64_t root_media_id, const char *root_name) noexcept {
    if (mode_now() != Mode::Persistent) return;
    if (root_media_id != 0u && root_media_id == g_st.root_media_id) {
        klog("[pectin:nv] keystore is on the startup disk of BSD root %s (%s)\n", root_name, g_st.root_label);
    } else {
        klog("[pectin:nv] ERROR: keystore was bound to the IOMedia selected by %s, but BSD root %s is a "
             "different IOMedia\n",
             g_st.root_label, root_name);
    }
}

extern "C" bool pectin_nv_is_persistent() noexcept {
    return __atomic_load_n(&g_st.mode, __ATOMIC_ACQUIRE) == static_cast<uint32_t>(Mode::Persistent);
}

}  // namespace pectin::nvstore

/* ------------------------------------------------------------------------------------------ */
/* Entry points branched to from the kernelcache.                                              */

using namespace pectin;
using namespace pectin::nvstore;

namespace {
IOLock *ean_enter() noexcept {
    wait_decided();
    return store_lock();
}
}  // namespace

extern "C" uint32_t pectin_nv_ean_get_size(void *, uint32_t key) noexcept {
    IOLock *lk = ean_enter();
    if (!lk) return 0u;
    platform::ScopedIoLock guard(lk);
    return pectin_keystore_info(key, false);
}

extern "C" uint32_t pectin_nv_ean_get_update_count(void *, uint32_t key) noexcept {
    IOLock *lk = ean_enter();
    if (!lk) return 0u;
    platform::ScopedIoLock guard(lk);
    return pectin_keystore_info(key, true);
}

extern "C" IOReturn pectin_nv_ean_read(void *, uint32_t key, void *buf, uint32_t len) noexcept {
    if (!buf) return kIOReturnBadArgument;
    IOLock *lk = ean_enter();
    if (!lk) return kIOReturnNoResources;
    platform::ScopedIoLock guard(lk);
    return pectin_keystore_read(&g_journal, key, buf, nullptr, len);
}

extern "C" IOReturn pectin_nv_ean_read_md(void *, uint32_t key, IOMemoryDescriptor *md, uint32_t len) noexcept {
    if (!md || kpi_IOMemoryDescriptor_getLength(md) < len) return kIOReturnBadArgument;
    IOLock *lk = ean_enter();
    if (!lk) return kIOReturnNoResources;
    platform::ScopedIoLock guard(lk);
    return pectin_keystore_read(&g_journal, key, nullptr, md, len);
}

extern "C" IOReturn pectin_nv_ean_write(void *, uint32_t key, void *buf, uint32_t len) noexcept {
    if (!buf) return kIOReturnBadArgument;
    IOLock *lk = ean_enter();
    if (!lk) return kIOReturnNoResources;
    platform::ScopedIoLock guard(lk);
    return pectin_keystore_write(&g_journal, static_cast<uint32_t>(mode_now()), key, buf, nullptr, len);
}

extern "C" IOReturn pectin_nv_ean_write_md(void *, uint32_t key, IOMemoryDescriptor *md, uint32_t len) noexcept {
    if (!md || kpi_IOMemoryDescriptor_getLength(md) < len) return kIOReturnBadArgument;
    IOLock *lk = ean_enter();
    if (!lk) return kIOReturnNoResources;
    platform::ScopedIoLock guard(lk);
    return pectin_keystore_write(&g_journal, static_cast<uint32_t>(mode_now()), key, nullptr, md, len);
}

extern "C" IOReturn pectin_nv_ean_swap(void *, uint32_t key_a, uint32_t key_b) noexcept {
    IOLock *lk = ean_enter();
    if (!lk) return kIOReturnNoResources;
    platform::ScopedIoLock guard(lk);
    return pectin_keystore_swap(&g_journal, static_cast<uint32_t>(mode_now()), key_a, key_b);
}

extern "C" IOReturn pectin_nv_ean_erase(void *, uint32_t key) noexcept {
    IOLock *lk = ean_enter();
    if (!lk) return kIOReturnNoResources;
    platform::ScopedIoLock guard(lk);
    return pectin_keystore_erase(&g_journal, static_cast<uint32_t>(mode_now()), key);
}
