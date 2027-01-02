/* IOKit IOAccelerator service (`PectinV3DAccelerator`) & Sandbox-compatible
 * `IOAccelV3DUserClient` for Broadcom VideoCore VII (V3D 7.1.7) on macOS 27.2.1.
 *
 * externalMethod selectors:
 *   0: GET_INFO   -> structOut (DeviceInfo)
 *   1: SET_CLOCKS -> scalarIn[0]=armMHz, scalarIn[1]=v3dMHz -> scalarOut[0..1]=actual
 *   2: CREATE_BO  -> scalarIn[0]=sizeBytes -> scalarOut[0]=handle, [1]=gpuVa, [2]=alignedSize
 *   3: FREE_BO    -> scalarIn[0]=handle
 *   4: SUBMIT_TFU -> structIn (TfuJobReq) -> scalarOut[0]=elapsedUs
 *   5: SUBMIT_CL  -> structIn (ClJobReq)  -> scalarOut[0]=elapsedUs
 *   6: SUBMIT_CSD -> structIn (CsdJobReq) -> scalarOut[0]=elapsedUs
 *   7: CACHE_SYNC -> scalarIn[0]=handle
 *  32..36: HEVC decoder, see hevc_uapi.h
 *  37: watchdog for tests, see hevc_guard.hpp
 *  16: SCANOUT_ACQUIRE -> scalarIn[0]=timeout_us -> scalarOut[0]=back index, [1]=back gpuVa,
 *                         [2]=size, [3]=front index  (kIOReturnUnsupported: single buffer only)
 *  17: SCANOUT_FLIP    -> scalarIn[0]=index -> scalarOut[0]=HVS frame counter when armed
 * clientMemoryForType(type = boHandle): zero-copy maps BO directly into caller VM!
 */

#include "v3d_service.hpp"
#include "display_bcm2712.hpp"
#include "v3d71_hw.hpp"
#include "../../crates/driver-gpu/native/submission.hpp"
#include "../../crates/driver-gpu/native/service.hpp"
#include "vc_mailbox.hpp"
#include "hevc_guard.hpp"
#include "hevc_service.hpp"
#include "vma2_kpi.hpp"
#include "uart_log.hpp"
#include "../../crates/driver-display/native/direct.hpp"

namespace pectin::v3d_svc {

namespace {

inline constexpr uint32_t kSgxInstanceSize = 0x180u;
inline constexpr uint32_t kSvcInstanceSize = 0x400u;
inline constexpr uint32_t kUcInstanceSize  = 0x200u;
inline constexpr uint32_t kUcTaskOffset    = 0x180u;

struct ServiceClass {
    CustomMetaClass type;
    uint64_t *methods;
};
ServiceClass profilerNode{}, scaler{}, accelerator{}, clients{};

static_assert(kUcTaskOffset == 0x180 && kUcInstanceSize == 0x200);
static_assert(kUcTaskOffset + sizeof(task_t) <= kUcInstanceSize);
inline task_t &client_task(void *self) noexcept {
    auto *storage = static_cast<uint8_t *>(self);
    return *reinterpret_cast<task_t *>(storage + kUcTaskOffset);
}

using DtorFn = void (*)(void *);
DtorFn g_uc_base_dtor = nullptr;

struct SimpleReporter;
extern "C" {
SimpleReporter *kpi_IOSimpleReporter_with(IOService *, uint16_t, uint64_t);
IOReturn kpi_IOSimpleReporter_setValue(SimpleReporter *, uint64_t, int64_t);
IOReturn kpi_IOReporter_addChannel(SimpleReporter *, uint64_t, const char *);
IOReturn kpi_IOReportLegend_addReporterLegend(IOService *, SimpleReporter *, const char *, const char *);
IOReturn kpi_IOReporter_configureReport(SimpleReporter *, void *, uint32_t, void *, void *);
IOReturn kpi_IOReporter_updateReport(SimpleReporter *, void *, uint32_t, void *, void *);
}

inline constexpr uint64_t kSwapChannelId = 0x494f4d4642553031ULL; // IOMFBU01
inline constexpr uint16_t kSwapCategory  = 0x0002u;               // kIOReportCategoryPeripheral
inline constexpr uint64_t kSwapUnit      = 0x6400000000000000ULL; // kIOReportUnitEvents
SimpleReporter *g_swap_reporter = nullptr;

IOReturn svc_configureReport(IOService *, void *list, uint32_t action, void *result,
                             void *destination) noexcept {
    auto *r = __atomic_load_n(&g_swap_reporter, __ATOMIC_ACQUIRE);
    return r ? kpi_IOReporter_configureReport(r, list, action, result, destination)
             : kIOReturnUnsupported;
}

IOReturn svc_updateReport(IOService *, void *list, uint32_t action, void *result,
                          void *destination) noexcept {
    auto *r = __atomic_load_n(&g_swap_reporter, __ATOMIC_ACQUIRE);
    if (!r) return kIOReturnUnsupported;
    const auto stats = display::scanout_stats(0u);
    kpi_IOSimpleReporter_setValue(r, kSwapChannelId, static_cast<int64_t>(stats.confirmed));
    return kpi_IOReporter_updateReport(r, list, action, result, destination);
}

inline constexpr uint32_t kMaxTrackedClients = 64u;
struct ClientUsage {
    IOService *svc;
    uintptr_t owner;
    uint64_t gpu_ns;
    uint64_t last_ns;
    bool dirty;
};
using v3d::QueueStatus;
static_assert(PECTIN_QUEUE_WORDS == 7 && PECTIN_QUEUE_PAIRED == 5 && PECTIN_QUEUE_FAULT == 6);
static_assert(sizeof(QueueStatus) == 56 && alignof(QueueStatus) == 8);
static_assert(offsetof(QueueStatus, submitted) == 0 && offsetof(QueueStatus, completed) == 8);
static_assert(offsetof(QueueStatus, last_failed) == 16 && offsetof(QueueStatus, failed_jobs) == 24);
static_assert(offsetof(QueueStatus, queued) == 32 && offsetof(QueueStatus, paired) == 40);
static_assert(offsetof(QueueStatus, outcome) == 48 && offsetof(QueueStatus, fault) == 49);
extern "C" IOReturn pectin_gpu_queue_reply(const QueueStatus *, const uint64_t *, bool,
                                          uint64_t *, uint32_t *) noexcept;

static_assert(kMaxTrackedClients == 64 && sizeof(ClientUsage) == 40 && alignof(ClientUsage) == 8);
static_assert(offsetof(ClientUsage, svc) == 0 && offsetof(ClientUsage, owner) == 8);
static_assert(offsetof(ClientUsage, gpu_ns) == 16 && offsetof(ClientUsage, last_ns) == 24);
static_assert(offsetof(ClientUsage, dirty) == 32);
extern "C" void pectin_gpu_remove_client(ClientUsage *, uintptr_t) noexcept;
extern "C" void pectin_gpu_account_time(ClientUsage *, uintptr_t, uint64_t, uint64_t) noexcept;
extern "C" void pectin_gpu_collect_usage(ClientUsage *, void *,
                                         void (*)(void *, void *, uint64_t, uint64_t) noexcept) noexcept;
IOLock *g_client_lock = nullptr;
ClientUsage *g_client_usage = nullptr;

void track_client_remove(void *self) noexcept {
    if (!g_client_lock || !g_client_usage) return;
    const uintptr_t owner = reinterpret_cast<uintptr_t>(self);
    kpi_IOLockLock(g_client_lock);
    pectin_gpu_remove_client(g_client_usage, owner);
    kpi_IOLockUnlock(g_client_lock);
}

void publish_client_usage() noexcept {
    if (!g_client_lock || !g_client_usage) return;
    struct Snapshot {
        IOService *svc;
        uint64_t gpu_ns;
        uint64_t last_ns;
    };
    Snapshot batch[kMaxTrackedClients];
    uint32_t count = 0u;
    kpi_IOLockLock(g_client_lock);
    Snapshot *next = batch;
    pectin_gpu_collect_usage(g_client_usage, &next,
        [](void *out, void *service, uint64_t gpu_ns, uint64_t last_ns) noexcept {
            kpi_OSObject_retain(static_cast<const OSObject *>(service));
            auto &cursor = *static_cast<Snapshot **>(out);
            *cursor++ = {static_cast<IOService *>(service), gpu_ns, last_ns};
        });
    count = static_cast<uint32_t>(next - batch);
    kpi_IOLockUnlock(g_client_lock);
    for (uint32_t i = 0u; i < count; ++i) {
        if (OSArray *arr = kpi_OSArray_withCapacity(1u)) {
            if (batch[i].gpu_ns > 0ULL) {
                if (OSDictionary *entry = kpi_OSDictionary_withCapacity(3u)) {
                    if (OSObject *api = kpi_OSString_withCString("Metal")) {
                        kpi_OSDictionary_setObject(entry, "API", api);
                        kpi_OSObject_release(api);
                    }
                    if (OSObject *n = kpi_OSNumber_withNumber(batch[i].last_ns, 64u)) {
                        kpi_OSDictionary_setObject(entry, "lastSubmittedTime", n);
                        kpi_OSObject_release(n);
                    }
                    if (OSObject *n = kpi_OSNumber_withNumber(batch[i].gpu_ns, 64u)) {
                        kpi_OSDictionary_setObject(entry, "accumulatedGPUTime", n);
                        kpi_OSObject_release(n);
                    }
                    kpi_OSArray_setObject(arr, reinterpret_cast<OSObject *>(entry));
                    kpi_OSObject_release(reinterpret_cast<const OSObject *>(entry));
                }
            }
            kpi_IORegistryEntry_setPropObj(batch[i].svc, "AppUsage",
                                           reinterpret_cast<OSObject *>(arr));
            kpi_OSObject_release(reinterpret_cast<const OSObject *>(arr));
        }
        kpi_OSObject_release(reinterpret_cast<const OSObject *>(batch[i].svc));
    }
}

const OSMetaClass *sgx_getMetaClass(const void *) noexcept { return profilerNode.type.as_meta(); }
const OSMetaClass *scaler_getMetaClass(const void *) noexcept { return scaler.type.as_meta(); }

/* =========================================================================
 * IOAccelV3DUserClient virtual methods
 * ========================================================================= */
const OSMetaClass *uc_getMetaClass(const void *) noexcept { return clients.type.as_meta(); }
OSObject *uc_alloc(const OSMetaClass *) noexcept { return nullptr; }

inline uintptr_t uc_owner(const void *self) noexcept {
    return reinterpret_cast<uintptr_t>(self);
}

void uc_release_bos(void *self, const char *why) noexcept {
    /* First, because the decoder may still write to this client's buffers. */
    pectin::hevc::service::close_owner(uc_owner(self));
    pectin::hevc::guard::disarm(uc_owner(self));     /* last: a close that hangs must restart */
    display::release_dual_presentation(uc_owner(self));
    display::scanout_release(uc_owner(self));
    const uint32_t n = v3d::release_owner(uc_owner(self));
    if (n) vlog("[pectin:gpu] %s: freed %u BO(s) left by client %p\n", why, n, self);
}

void uc_dtor_d1(void *self) noexcept {
    track_client_remove(self);
    uc_release_bos(self, "dtor");
    if (g_uc_base_dtor) g_uc_base_dtor(self);
}

void uc_dtor_d0(void *self) noexcept {
    uc_dtor_d1(self);
    kpi_IOFreeData(self, kUcInstanceSize);
}

bool uc_initWithTask4(void *self, task_t task, void *security, uint32_t type,
                      OSDictionary *props) noexcept {
    const ClientInit init{task, security, type, props, g_client_lock, g_client_usage};
    return pectin_gpu_initialize_client(self, &init);
}

IOReturn uc_clientClose(void *self) noexcept {
    track_client_remove(self);
    uc_release_bos(self, "clientClose");
    kpi_IOService_terminate(static_cast<IOService *>(self), 0u);
    return kIOReturnSuccess;
}

/* Memory type 0xFB00 maps the live scanout framebuffer. WindowServer (uid _windowserver, not
 * root) presents through it, so it is open to any client that can open this user client;
 * on this single-user bring-up system that is a documented policy, not an oversight. */
IOReturn uc_clientMemoryForType(void *self, uint32_t type, IOOptionBits *options,
                                IOMemoryDescriptor **memory) noexcept {
    if (!memory || !v3d::is_online()) return kIOReturnBadArgument;
    const bool screen = type >= PECTIN_FB_PRIMARY && type <= PECTIN_FB_SECOND_BACK;
    const uint32_t which = type - PECTIN_FB_PRIMARY;   /* display * 2 + buffer */
    IOMemoryDescriptor *md = screen ? display::retain_scanout_memory(which & 1u, which >> 1)
                                    : v3d::retain_bo_memory(type, uc_owner(self));
    if (!md) return kIOReturnNotFound;
    *memory = md;
    /* kIOMapCopybackCache (0x300) maps V3D BOs as Normal Cacheable WB RAM (SIMD memcpy-safe + fast CPU writes,
     * flushed via dc civac in SUBMIT_CL_BATCH / CACHE_SYNC); keep default for HDMI FB (0xFB00). The second
     * scanout buffer (0xFB01, RAM the display reads directly) is mapped write-combined (kIOMapWriteCombineCache)
     * so CPU-written frames reach memory without cache maintenance. */
    if (options) {
        *options = !screen ? 0x00000300u : (which & 1u) || display::fb_is_dram(which >> 1) ? 0x00000400u : 0u;
    }
    return kIOReturnSuccess;
}


// The native engine signature selects the wire record and completion type.
// Keep the actual device call between request validation and reply publication.
template<class Result, class Job>
IOReturn submit(IOExternalMethodArguments &request, uintptr_t owner,
                Result (*run)(const Job &, uintptr_t, uint64_t *) noexcept) noexcept {
    constexpr bool queued = __is_same(Result, v3d::V2Result);
    static_assert(queued || __is_same(Result, bool));
    const bool output = request.scalarOutput && request.scalarOutputCount;
    Job copy;
    if (!pectin_gpu_prepare_job(request.structureInput, request.structureInputSize, &copy, sizeof copy,
                                queued, output)) return kIOReturnBadArgument;
    uint64_t value = 0;
    const auto result = run(copy, owner, &value);
    return pectin_gpu_job_reply(queued, static_cast<uint32_t>(result), value,
                                output ? request.scalarOutput : nullptr, &request.scalarOutputCount);
}

template<class Acquire>
IOReturn publish_buffer(IOExternalMethodArguments &request, IOReturn failure, Acquire acquire) noexcept {
    const auto capacity = request.scalarOutput ? request.scalarOutputCount : 0u;
    if (!pectin_gpu_can_publish(capacity)) return kIOReturnBadArgument;
    v3d::BoCreateResult result{};
    const bool acquired = acquire(result);
    return pectin_gpu_buffer_reply(acquired ? &result : nullptr, failure,
                                   request.scalarOutput, &request.scalarOutputCount);
}

IOReturn uc_externalMethod(void *self, uint32_t selector, IOExternalMethodArguments *args,
                           IOExternalMethodDispatch *, OSObject *, void *) noexcept {
    if (!args) return kIOReturnBadArgument;
    switch (selector) {
        case 32u: case 33u: case 34u: case 35u: case 36u:
            return pectin::hevc::service::call(uc_owner(self), selector, *args);
        case 37u:
            return pectin::hevc::guard::call(uc_owner(self),
                client_task(self), *args);
        case PECTIN_GPU_INFO: {  /* GET_INFO */
            if (!args->structureOutput || args->structureOutputSize < sizeof(v3d::DeviceInfo)) {
                return kIOReturnBadArgument;
            }
            v3d::DeviceInfo info{};
            v3d::query_info(info);
            mem_copy(args->structureOutput, &info, sizeof(info));
            args->structureOutputSize = sizeof(info);
            return kIOReturnSuccess;
        }
        case PECTIN_SET_CLOCKS: {  /* SET_CLOCKS */
            if (args->scalarInputCount < 2u || !args->scalarInput) return kIOReturnBadArgument;
            uint32_t actual_arm = 0, actual_v3d = 0;
            mbox::set_target_clocks(static_cast<uint32_t>(args->scalarInput[0]),
                                    static_cast<uint32_t>(args->scalarInput[1]),
                                    &actual_arm, &actual_v3d);
            if (args->scalarOutput && args->scalarOutputCount >= 2u) {
                args->scalarOutput[0] = actual_arm;
                args->scalarOutput[1] = actual_v3d;
                args->scalarOutputCount = 2u;
            }
            return kIOReturnSuccess;
        }
        case PECTIN_CREATE_BUFFER:
            if (!args->scalarInput || !args->scalarInputCount) return kIOReturnBadArgument;
            return publish_buffer(*args, kIOReturnNoMemory, [&](auto &buffer) {
                return v3d::create_bo(args->scalarInput[0], uc_owner(self), buffer);
            });
        case PECTIN_RELEASE_BUFFER: {  /* FREE_BO */
            if (args->scalarInputCount < 1u || !args->scalarInput) return kIOReturnBadArgument;
            return v3d::destroy_bo(static_cast<uint32_t>(args->scalarInput[0]), uc_owner(self))
                       ? kIOReturnSuccess
                       : kIOReturnNotFound;
        }
        case PECTIN_SUBMIT_TFU:   return submit(*args, uc_owner(self), v3d::submit_tfu);
        case PECTIN_SUBMIT_CL:    return submit(*args, uc_owner(self), v3d::submit_cl);
        case PECTIN_SUBMIT_CSD:   return submit(*args, uc_owner(self), v3d::submit_csd);
        case PECTIN_SUBMIT_BATCH: return submit(*args, uc_owner(self), v3d::submit_cl_batch);
        case PECTIN_SUBMIT_CL2:   return submit(*args, uc_owner(self), v3d::submit_cl_v2);
        case PECTIN_SUBMIT_CSD2:  return submit(*args, uc_owner(self), v3d::submit_csd_v2);
        case PECTIN_SUBMIT_TFU2:  return submit(*args, uc_owner(self), v3d::submit_tfu_v2);
        case PECTIN_SYNC_BUFFER: {  /* CACHE_SYNC */
            if (args->scalarInputCount < 1u || !args->scalarInput) return kIOReturnBadArgument;
            return v3d::cache_sync_bo(static_cast<uint32_t>(args->scalarInput[0]), uc_owner(self))
                       ? kIOReturnSuccess
                       : kIOReturnNotFound;
        }
        case PECTIN_IMPORT_SURFACE:
            if (!args->scalarInput || !args->scalarInputCount) return kIOReturnBadArgument;
            return publish_buffer(*args, kIOReturnNotFound, [&](auto &buffer) {
                const auto task = client_task(self);
                return v3d::import_iosurface(static_cast<uint32_t>(args->scalarInput[0]), task,
                                             uc_owner(self), buffer);
            });
        case PECTIN_FRAMEBUFFER_INFO: {  /* GET_FB_INFO([display]) -> [0]=framebuffer generation (HDMI hot-plug), [1]=w, [2]=h, [3]=stride, [4]=size[, [5]=nits of white in HDR10, 0 in SDR] */
            const auto request = display::scanout_request(selector, *args);
            if (!request.valid) return kIOReturnBadArgument;
            display::FramebufferDesc fb{};
            const auto generation = display::fb_snapshot(fb, static_cast<uint32_t>(request.argument));
            display::pectin_scanout_framebuffer_reply(&fb, generation, args->scalarOutput, request.words);
            args->scalarOutputCount = request.words;
            return kIOReturnSuccess;
        }
        case PECTIN_FRAMEBUFFER_VA:
            return publish_buffer(*args, kIOReturnNotFound, [&](auto &buffer) {
                const auto request = display::scanout_request(selector, *args);
                const uint32_t which = static_cast<uint32_t>(request.argument);
                display::FramebufferDesc fb{};
                (void)display::fb_snapshot(fb, which);
                return v3d::map_screen_buffer(which, 0u, fb.phys_addr, fb.size, buffer);
            });
        case PECTIN_WAIT_SEQNO:     /* WAIT_SEQNO: scalarIn[0] = seqno, [1] = timeout_us (0 = poll) */
        case PECTIN_QUERY_QUEUE: {   /* QUERY_QUEUE */
            v3d::QueueStatus st;
            mem_zero(&st, sizeof(st));
            bool done = true;
            if (selector == PECTIN_WAIT_SEQNO) {
                if (args->scalarInputCount < 2u || !args->scalarInput) return kIOReturnBadArgument;
                const bool release = args->scalarInputCount == 3 &&
                    args->scalarInput[2] == PECTIN_WAIT_RELEASE && args->scalarInput[1] != 0;
                done = v3d::wait_seqno(args->scalarInput[0], args->scalarInput[1], st,
                                       release ? uc_owner(self) : 0);
            } else {
                v3d::query_queue(st);
            }
            const auto *sequence = selector == PECTIN_WAIT_SEQNO ? args->scalarInput : nullptr;
            return pectin_gpu_queue_reply(&st, sequence, done, args->scalarOutput, &args->scalarOutputCount);
        }
        case PECTIN_ACQUIRE_SCANOUT: {  /* SCANOUT_ACQUIRE */
            const auto request = display::scanout_request(selector, *args);
            if (!request.valid) return kIOReturnBadArgument;
            const uint64_t timeout_us = request.argument;
            display::ScanoutBuffer buf;
            mem_zero(&buf, sizeof(buf));
            const display::ScanoutResult r = display::scanout_acquire(uc_owner(self), timeout_us, buf);
            if (r == display::ScanoutResult::kBusy) return kIOReturnBusy;
            if (r != display::ScanoutResult::kOk) return kIOReturnUnsupported;
            v3d::BoCreateResult res{};
            display::FramebufferDesc fb{};
            (void)display::fb_snapshot(fb);
            const bool mapped = (buf.index == 0u) ? v3d::map_screen_buffer(0u, 0u, fb.phys_addr, fb.size, res)
                                                  : v3d::map_screen_buffer(0u, 1u, buf.phys, buf.size, res);
            if (!mapped) return kIOReturnNoMemory;
            display::pectin_scanout_acquired(&buf, res.gpu_va, res.handle, args->scalarOutput, request.words);
            args->scalarOutputCount = request.words;
            return kIOReturnSuccess;
        }
        case PECTIN_FLIP_SCANOUT: {  /* SCANOUT_FLIP */
            const auto request = display::scanout_request(selector, *args);
            if (!request.valid) return kIOReturnBadArgument;
            uint32_t frame = 0;
            const auto r = display::scanout_flip(uc_owner(self), static_cast<uint32_t>(request.argument), &frame);
            if (request.words) {
                args->scalarOutput[0] = frame;
                args->scalarOutputCount = request.words;
            }
            switch (r) {
                case display::ScanoutResult::kOk:       return kIOReturnSuccess;
                case display::ScanoutResult::kBusy:     return kIOReturnBusy;
                case display::ScanoutResult::kBadState: return kIOReturnBadArgument;
                default:                                return kIOReturnUnsupported;
            }
        }
        case PECTIN_ENABLE_DISPLAY_SWAPS: { /* ENABLE_DISPLAY_SWAPS, version 2 */
            if (args->scalarInputCount != 1u || !args->scalarInput ||
                args->scalarInput[0] != 2u || !args->scalarOutput || args->scalarOutputCount < 1u) {
                return kIOReturnBadArgument;
            }
            // The negotiated route is owned by the WindowServer task, not by applications.
            constexpr uint32_t kWindowServerUid = 88u;
            char name[32];
            mem_zero(name, sizeof(name));
            kpi_proc_selfname(name, sizeof(name));
            constexpr char expected[] = "WindowServer";
            const void *cred = kpi_kauth_cred_get();
            if (!cred || kpi_kauth_cred_getuid(cred) != kWindowServerUid) return kIOReturnUnsupported;
            for (size_t i = 0; i < sizeof(expected); ++i) {
                if (name[i] != expected[i]) return kIOReturnUnsupported;
            }
            const auto task = client_task(self);
            const IOReturn rc = display::enable_dual_presentation(task, uc_owner(self));
            if (rc == kIOReturnSuccess) {
                args->scalarOutput[0] = 2u;
                args->scalarOutputCount = 1u;
            }
            return rc;
        }
        case PECTIN_REGISTER_SCANOUT_CONVERSION: { /* REGISTER_SCANOUT_CONVERSION(surface id, BGRA BO, bytes per row) */
            if (args->scalarInputCount != 4u || !args->scalarInput) return kIOReturnBadArgument;
            const auto *input = args->scalarInput;
            if ((input[0] | input[1] | input[2] | input[3]) > 0xffffffffu) return kIOReturnBadArgument;
            const auto task = client_task(self);
            const auto owner = uc_owner(self);
            if (!display::owns_dual_presentation(task, owner)) return kIOReturnUnsupported;
            display::direct_forget(static_cast<uint32_t>(input[0]));
            return v3d::register_scanout_conversion(static_cast<uint32_t>(input[0]), task, owner,
                                                  static_cast<uint32_t>(input[1]), static_cast<uint32_t>(input[2]),
                                                  static_cast<uint32_t>(input[3]))
                ? kIOReturnSuccess : kIOReturnBadArgument;
        }
        case PECTIN_DIRECT_SCANOUT: { /* DIRECT_SCANOUT: (0, surface, width, height, pitch, display) -> index, gpu va, size, handle
                     *                 (1, surface, index[, seqno, display]): drawn, or being drawn by that job.
                     *                 (2, surface, index, untouched, display): given up, 1 if no GPU job was sent. Bit 8 requests a full redraw after history loss, bits 16 and up are the nits of white in HDR10.
                     *                 (3, surface, 0): has a new picture that its next swap must copy.
                     *                 (4, surface, 0) -> ticket: its picture is drawn later, a swap has to wait.
                     *                 (5, surface, ticket): drawn or given up. Carries out a swap that waited.
                     *                 (6, surface, ticket) -> whether its swap waits.
                     *                 (7, surface, 0) -> the display that its next picture can be drawn to, 2: none.
                     *                 (8, 0, change, change) -> display, surface, change: sleeps until the picture on a
                     *                 display has another tint than macOS wants. The inputs are changes given up for
                     *                 each display. Needs a connection of its own: display::tint_wait().
                     *                 (9, ...): like 0, for that picture. Shown without a swap.
                     *                 (10, 0, 0, 0, display) -> tint, nits of white, matrix, tone.
                     *                 (11, surface, conversion, pitch, tint, display): shows that picture again from its new
                     *                 conversion, or without one. 0 and 9 -> also the tint, the matrix (32.32, by rows) and
                     *                 the tone (contrast in 16.16, bit 31 inverts). */
            display::DirectCommand command;
            if (!display::pectin_scanout_direct(args->scalarInput, args->scalarInputCount,
                                                 args->scalarOutput ? args->scalarOutputCount : 0u, &command))
                return kIOReturnBadArgument;
            return display::dispatch_direct(command, client_task(self), uc_owner(self), *args);
        }
        default:
            return kIOReturnUnsupported;
    }
}

/* =========================================================================
 * PectinV3DAccelerator IOService virtual methods
 * ========================================================================= */
const OSMetaClass *svc_getMetaClass(const void *) noexcept { return accelerator.type.as_meta(); }
OSObject *svc_alloc(const OSMetaClass *) noexcept { return nullptr; }
void svc_dtor_noop(void *) noexcept {}

IOReturn svc_newUserClient5(void *self, task_t owning_task, void *security_id, uint32_t type,
                            OSDictionary *properties, IOUserClient **handler) noexcept {
    const ClientInit init{owning_task, security_id, type, properties, g_client_lock, g_client_usage};
    return pectin_gpu_open_client(clients.type.as_meta(), clients.methods, self, handler, &init);
}

IOReturn svc_newUserClient4(void *self, task_t owning_task, void *security_id, uint32_t type,
                            IOUserClient **handler) noexcept {
    return svc_newUserClient5(self, owning_task, security_id, type, nullptr, handler);
}

struct AcceleratorBase {
    const OSMetaClass *meta;
    const uint64_t *table;
    uint32_t slots;
    decltype(&kpi_IOGPU_ctor) construct;
};

AcceleratorBase accelerator_base() noexcept {
    const int status = kpi_OSKextLoadKextWithIdentifier("com.apple.iokit.IOGPUFamily");
    if (!status && *reinterpret_cast<const volatile uint64_t *>(&kpi_gMetaClass_IOGPU))
        return {&kpi_gMetaClass_IOGPU, kpi_vtable_IOGPU, kpi::kVtableSlotsIOGPU, kpi_IOGPU_ctor};
    return {&kpi_gMetaClass_IOAccelerator, kpi_vtable_IOAccelerator,
            kpi::kVtableSlotsIOAccelerator, kpi_IOAccelerator_ctor};
}

bool define_classes(const OSMetaClass *base_meta, bool &hasNode, bool &hasScaler) noexcept {
    void *mod = kpi_OSMetaClass_preModLoad("com.apple.driver.FairPlayIOKit");
    hasNode =
        profilerNode.type.init("PectinPi5SGXNode", &kpi_gMetaClass_IOService, kSgxInstanceSize, svc_alloc);
    hasScaler =
        scaler.type.init("AppleM2ScalerParavirtDriver", &kpi_gMetaClass_IOService, kSgxInstanceSize, svc_alloc);
    if (!clients.type.init("IOAccelV3DUserClient", &kpi_gMetaClass_IOUserClient, kUcInstanceSize, uc_alloc) ||
        !accelerator.type.init("PectinV3DAccelerator", base_meta, kSvcInstanceSize, svc_alloc)) {
        if (mod) kpi_OSMetaClass_postModLoad(mod);
        klog("[pectin:gpu] failed to init OSMetaClass\n");
        return false;
    }
    if (mod) kpi_OSMetaClass_postModLoad(mod);

    return pectin_gpu_prepare_service(&clients.methods, kpi_vtable_IOUserClient,
                                      kpi::kVtableSlotsIOUserClient, [](auto *methods) {
        g_uc_base_dtor = reinterpret_cast<DtorFn>(methods[kpi::kSlotDtorD1]);
        set_vslot(methods, kpi::kSlotDtorD1, uc_dtor_d1);
        set_vslot(methods, kpi::kSlotDtorD0, uc_dtor_d0);
        set_vslot(methods, kpi::kSlotGetMetaClass, uc_getMetaClass);
        set_vslot(methods, kpi::kSlotUCInitWithTask4, uc_initWithTask4);
        set_vslot(methods, kpi::kSlotUCClientClose, uc_clientClose);
        set_vslot(methods, kpi::kSlotUCClientMemoryForType, uc_clientMemoryForType);
        set_vslot(methods, kpi::kSlotUCExternalMethod, uc_externalMethod);
    });
}

template<class Meta>
void permanent_methods(uint64_t *methods, Meta meta) noexcept {
    set_vslot(methods, kpi::kSlotDtorD1, svc_dtor_noop);
    set_vslot(methods, kpi::kSlotDtorD0, svc_dtor_noop);
    set_vslot(methods, kpi::kSlotGetMetaClass, meta);
}

void describe_gpu(IOService *svc, const v3d::DeviceInfo &gpu) noexcept {
    kpi_IORegistryEntry_setName(svc, "PectinV3DAccelerator", nullptr);
    kpi_IORegistryEntry_setPropStr(svc, "IOClass", "PectinV3DAccelerator");
    kpi_IORegistryEntry_setPropStr(svc, "IOMatchCategory", "IOAccelerator");
    kpi_IORegistryEntry_setPropStr(svc, "IOUserClientClass", "IOAccelV3DUserClient");
    kpi_IORegistryEntry_setPropStr(svc, "MetalPluginName", "PectinMetal");
    kpi_IORegistryEntry_setPropStr(svc, "MetalPluginClassName", "PectinV3DDevice");
    /* OpenGL and OpenCL ask the accelerator for their renderer. This one translates both to Metal, as on Apple's
     * GPUs. */
    kpi_IORegistryEntry_setPropStr(svc, "IOGLBundleName", "AppleMetalOpenGLRenderer");
    const char *model = "Broadcom VideoCore VII";
    if (gpu.ver == 71u && gpu.iprev == 7u) model = "Broadcom VideoCore VII (V3D 7.1.7)";
    if (gpu.ver == 71u && gpu.iprev == 10u) model = "Broadcom VideoCore VII (V3D 7.1.10)";
    kpi_IORegistryEntry_setPropStr(svc, "model", model);
    kpi_IORegistryEntry_setPropU64(svc, "IOAccelRevision", 2ULL, 32u);
    kpi_IORegistryEntry_setPropU64(svc, "IOAcceleratorTypes", 1ULL, 32u);
    kpi_IORegistryEntry_setPropU64(svc, "GPUCoreCount", gpu.total_qpus, 32u);
    kpi_IORegistryEntry_setPropU64(svc, "gpu-core-count", gpu.total_qpus, 32u);
    if (gpu.v3d_max_hz) kpi_IORegistryEntry_setPropU64(svc, "V3DMaxClockHz", gpu.v3d_max_hz, 32u);
}

// The permanent registry nodes historically publish after attachment even on
// a negative start result. Track that separately from a client open failure.
bool publish_node(IOService *node, IOService *parent) noexcept {
    if (!kpi_IOService_attach(node, parent)) return false;
    if (!kpi_IOService_start(node, parent)) klog("[pectin:gpu] registry node start returned false\n");
    kpi_IOService_registerService(node, 0);
    return true;
}

void construct_service(void *instance, const OSMetaClass *meta) noexcept {
    kpi_IOService_ctor(static_cast<IOService *>(instance), meta);
}

// SPDisplaysReporter looks up an sgx parent by name and reads its child's properties.
IOService *profiler_parent(IOService *resources, uint32_t cores) noexcept {
    if (!pectin_gpu_prepare_service(&profilerNode.methods, kpi_vtable_IOService, kpi::kVtableSlotsIOService,
                                    [](auto *m) { permanent_methods(m, sgx_getMetaClass); })) return resources;
    auto *sgx = pectin_gpu_create_service(profilerNode.type.as_meta(), profilerNode.methods,
                                            kSgxInstanceSize, construct_service);
    if (!sgx || !kpi_IOService_init(sgx, nullptr)) return resources;
    kpi_IORegistryEntry_setName(sgx, "sgx", nullptr);
    kpi_IORegistryEntry_setPropStr(sgx, "IOClass", "PectinPi5SGXNode");
    kpi_IORegistryEntry_setPropStr(sgx, "device_type", "sgx");
    kpi_IORegistryEntry_setPropU64(sgx, "gpu-core-count", cores, 32u);
    const uint32_t phandle = 0x56334401u;
    if (OSData *ph = kpi_OSData_withBytes(&phandle, sizeof(phandle))) {
        kpi_IORegistryEntry_setPropObj(sgx, "AAPL,phandle",
                                       reinterpret_cast<OSObject *>(ph));
        kpi_OSObject_release(reinterpret_cast<const OSObject *>(ph));
    }
    return publish_node(sgx, resources) ? sgx : resources;
}

/* QuartzCore offers HDR modes only on a Mac whose scaler processes HDR, which it looks up by this name in a
 * virtual machine. This one only says so and cannot be opened.
 * Unlike Apple: PectinMetal keeps the work itself on the GPU. */
void publish_scaler(IOService *resources) noexcept {
    if (!pectin_gpu_prepare_service(&scaler.methods, kpi_vtable_IOService, kpi::kVtableSlotsIOService,
                                    [](auto *m) { permanent_methods(m, scaler_getMetaClass); })) return;
    auto *node = pectin_gpu_create_service(scaler.type.as_meta(), scaler.methods,
                                            kSgxInstanceSize, construct_service);
    if (!node || !kpi_IOService_init(node, nullptr)) return;
    kpi_IORegistryEntry_setName(node, "AppleM2ScalerParavirtDriver", nullptr);
    if (OSDictionary *can = kpi_OSDictionary_withCapacity(1u)) {
        kpi_OSDictionary_setObject(can, "IOSurfaceAcceleratorCapabilitiesHDR", kpi_OSBoolean_withBoolean(true));
        kpi_IORegistryEntry_setPropObj(node, "IOSurfaceAcceleratorCapabilitiesDict", reinterpret_cast<OSObject *>(can));
        kpi_OSObject_release(reinterpret_cast<const OSObject *>(can));
    }
    (void)publish_node(node, resources);
}

IOService *publish_accelerator() noexcept {
    (void)hevc::service::init();
    if (!g_client_lock) g_client_lock = kpi_IOLockAlloc();
    if (!g_client_usage) {
        constexpr size_t bytes = sizeof(ClientUsage) * kMaxTrackedClients;
        g_client_usage = static_cast<ClientUsage *>(kpi_IOMallocData(bytes));
        if (g_client_usage) mem_zero(g_client_usage, bytes);
    }
    const auto base = accelerator_base();
    bool hasNode = false, hasScaler = false;
    if (!define_classes(base.meta, hasNode, hasScaler)) return nullptr;
    if (!pectin_gpu_prepare_service(&accelerator.methods, base.table, base.slots, [](auto *m) {
        permanent_methods(m, svc_getMetaClass);
        set_vslot(m, kpi::kSlotNewUserClient4, svc_newUserClient4);
        set_vslot(m, kpi::kSlotNewUserClient5, svc_newUserClient5);
        set_vslot(m, kpi::kSlotConfigureReport, svc_configureReport);
        set_vslot(m, kpi::kSlotUpdateReport, svc_updateReport);
    })) return nullptr;
    auto *svc = pectin_gpu_create_service(accelerator.type.as_meta(), accelerator.methods,
                                           kSvcInstanceSize, base.construct);
    if (!svc || !kpi_IOService_init(svc, nullptr)) return nullptr;
    v3d::DeviceInfo gpu{};
    v3d::query_info(gpu);
    describe_gpu(svc, gpu);
    auto *resources = kpi_IOService_getResourceService();
    if (!resources) return nullptr;
    if (hasScaler) publish_scaler(resources);
    auto *parent = hasNode ? profiler_parent(resources, gpu.total_qpus) : resources;
    if (!kpi_IOService_attach(svc, parent)) return nullptr;
    if (!kpi_IOService_start(svc, parent)) klog("[pectin:gpu] registry node start returned false\n");
    if (SimpleReporter *r = kpi_IOSimpleReporter_with(svc, kSwapCategory, kSwapUnit)) {
        if (kpi_IOReporter_addChannel(r, kSwapChannelId, "subframes(1)") == kIOReturnSuccess &&
            kpi_IOSimpleReporter_setValue(r, kSwapChannelId, 0) == kIOReturnSuccess &&
            kpi_IOReportLegend_addReporterLegend(svc, r, "DCP", "swap") == kIOReturnSuccess) {
            __atomic_store_n(&g_swap_reporter, r, __ATOMIC_RELEASE);
        } else {
            kpi_OSObject_release(reinterpret_cast<const OSObject *>(r));
        }
    }
    kpi_IOService_registerService(svc, 0);
    return svc;
}

} // namespace

bool register_service() noexcept {
    if (!v3d::is_online()) return false;
    switch (pectin_gpu_claim_service()) {
    case Claim::Build: {
        auto *service = publish_accelerator();
        pectin_gpu_finish_service(service);
        if (!service) return false;
        break;
    }
    case Claim::Published:
        break;
    case Claim::Unavailable:
        return false;
    }
    update_perf_stats();
    return true;
}

#if PECTIN_EL2_DIAGNOSTICS
// EL2 entry counts by class, on the existing fan poll for 60 minutes.
static void publish_entry_classes(uint64_t now) noexcept {
    static uint64_t stop = 0;
    if (stop && now > stop) return;
    if (!stop) stop = now + 3600000000ULL;
    register uint64_t x0 __asm__("x0") = 0x7777000cULL;
    register uint64_t x1 __asm__("x1"), x2 __asm__("x2"), x3 __asm__("x3");
    register uint64_t x4 __asm__("x4"), x5 __asm__("x5"), x6 __asm__("x6"), x7 __asm__("x7");
    register uint64_t x8 __asm__("x8"), x9 __asm__("x9"), x10 __asm__("x10");
    register uint64_t x11 __asm__("x11"), x12 __asm__("x12"), x13 __asm__("x13");
    __asm__ volatile("hvc #0" : "+r"(x0), "=r"(x1), "=r"(x2), "=r"(x3),
                     "=r"(x4), "=r"(x5), "=r"(x6), "=r"(x7), "=r"(x8), "=r"(x9),
                     "=r"(x10), "=r"(x11), "=r"(x12), "=r"(x13) : : "memory");
    if (x0 == ~0ULL) return;
    const uint64_t classes[] = {now, x0, x1, x2, x3, x4, x5, x6, x7, x8, x9, x10, x11, x12, x13};
    if (OSData *data = kpi_OSData_withBytes(classes, sizeof(classes))) {
        kpi_IORegistryEntry_setPropObj(pectin_gpu_current_service(), "PectinEL2Classes",
                                       reinterpret_cast<OSObject *>(data));
        kpi_OSObject_release(reinterpret_cast<const OSObject *>(data));
    }
}
#endif

void update_perf_stats() noexcept {
    if (!pectin_gpu_current_service()) return;
    static uint64_t prev_us = 0;
    const uint64_t now = now_usec();
    if (now <= prev_us) return;
    const uint64_t elapsed_us = prev_us ? now - prev_us : 0ULL;
    prev_us = now;
#if PECTIN_EL2_DIAGNOSTICS
    publish_entry_classes(now);
#endif
    v3d::PerfStats cur{};
    v3d::query_perf_stats(cur);

    static BusyTime previous{};
    const BusyTime current{cur.cl_us, cur.csd_us, cur.tfu_us};
    const auto [dev_pct, ren_pct, til_pct] = pectin_gpu_utilization(current, previous, elapsed_us);
    previous = current;

    const auto display_stats = display::scanout_stats(0u);
    const auto second_stats = display::scanout_stats(1u);
    OSDictionary *dict = kpi_OSDictionary_withCapacity(44u);
    if (!dict) return;
    auto put_u64 = [dict](const char *key, uint64_t val) noexcept {
        if (OSObject *n = kpi_OSNumber_withNumber(val, 64u)) {
            kpi_OSDictionary_setObject(dict, key, n);
            kpi_OSObject_release(n);
        }
    };
    put_u64("Device Utilization %", dev_pct);
    put_u64("Renderer Utilization %", ren_pct);
    put_u64("Tiler Utilization %", til_pct);
    mbox::Telemetry tel{};
    mbox::query_telemetry(tel);
    if (tel.temp_millic) put_u64("Temperature(C)", tel.temp_millic / 1000u);
    if (tel.v3d_cur_hz) put_u64("Core Clock(MHz)", tel.v3d_cur_hz / 1000000u);
    put_u64("In use system memory", cur.alloc_bytes);
    put_u64("Alloc system memory", cur.alloc_bytes);
    put_u64("In use system memory (driver)", cur.alloc_bytes);
    put_u64("PectinPrimaryFlipsArmed", display_stats.armed);
    put_u64("PectinPrimaryFlipsConfirmed", display_stats.confirmed);
    put_u64("PectinPrimaryFlipsUncertain", display_stats.uncertain);
    put_u64("PectinSecondFlipsArmed", second_stats.armed);
    put_u64("PectinSecondFlipsConfirmed", second_stats.confirmed);
    put_u64("PectinSecondCopiesStarted", second_stats.presentation.copies);
    put_u64("PectinSecondPresentationFailures", second_stats.presentation.failures);
    const auto &p = display_stats.presentation;
    put_u64("PectinPrimaryCopiesRejected", p.rejected);
    put_u64("PectinPrimaryCopiesStarted", p.copies);
    put_u64("PectinPrimaryPresentationFailures", p.failures);
    put_u64("PectinPrimaryExpired", p.expired);
    put_u64("PectinPrimarySuperseded", p.superseded);
    put_u64("PectinPrimaryEarlySwaps", p.early);
    put_u64("PectinPrimaryEarlySuperseded", p.early_superseded);
    put_u64("PectinPrimaryOtherHeld", p.other_held);
    put_u64("PectinPrimaryInvalidTarget", p.rejection.invalid);
    put_u64("PectinPrimaryMissingSurface", p.rejection.missing);
    put_u64("PectinPrimaryUnsupportedSource", p.rejection.unsupported);
    put_u64("PectinPrimaryNoConversion", p.rejection.unconverted);
    put_u64("PectinPrimaryBeforeAcquire", p.rejection.before_acquire);
    put_u64("PectinPrimaryMappingFailed", p.rejection.mapping);
    put_u64("PectinPrimaryRejectPresentUs", p.rejection.present_us);
    put_u64("PectinPrimaryRejectAcquireUs", p.rejection.acquire_us);
    put_u64("PectinPrimaryRejectHardwareUs", p.rejection.hardware_us);
    put_u64("PectinPrimaryRejectBuffersUs", p.rejection.buffers_us);
    put_u64("PectinPrimaryRejectResolveUs", p.rejection.resolve_us);
    put_u64("recoveryCount", cur.recoveries);
    put_u64("V3DFailedResetCount", cur.failed_resets);
    put_u64("V3DAddressBytes", cur.address_bytes);
    put_u64("V3DAddressHoles", cur.address_holes);
    put_u64("V3DAddressLostBytes", cur.address_lost_bytes);
    put_u64("V3DDeadlineExtensions", cur.deadline_extensions);
    put_u64("V3DJobTimeouts", cur.timeouts);
    put_u64("V3DJobPageFaults", cur.page_faults);
    put_u64("V3DJobOutOfMemory", cur.out_of_memory);
    kpi_IORegistryEntry_setPropObj(pectin_gpu_current_service(), "PerformanceStatistics",
                                   reinterpret_cast<OSObject *>(dict));
    kpi_OSObject_release(reinterpret_cast<const OSObject *>(dict));
    publish_client_usage();
}

void account_gpu_time(uintptr_t owner, uint64_t busy_us) noexcept {
    if (!owner || !busy_us || !g_client_lock || !g_client_usage) return;
    const uint64_t now = now_usec();
    kpi_IOLockLock(g_client_lock);
    pectin_gpu_account_time(g_client_usage, owner, busy_us, now);
    kpi_IOLockUnlock(g_client_lock);
}

}  // namespace pectin::v3d_svc
