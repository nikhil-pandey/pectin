// SPDX-License-Identifier: MIT
#pragma once

#include <stddef.h>
#include <stdint.h>

struct PE_Video;
namespace pectin { struct IOService; }

// C ABI shared by the display headers. Buffers and state are borrowed only
// for one call. The native caller keeps ownership of all mappings and locks.
namespace pectin::display {

struct Raster;
struct SwapReceipts;
struct AwaitedSwaps;
struct SurfaceDisplays;
struct ScanoutOutput { uint32_t width, height, port, filter; };
enum class Latch : uint8_t { pending, uncertain, confirmed };
struct ScanoutArm { uint64_t address; uint32_t ptr0, ptr1; };
static_assert(sizeof(ScanoutArm) == 16 && alignof(ScanoutArm) == 8);
static_assert(offsetof(ScanoutArm, ptr0) == 8 && offsetof(ScanoutArm, ptr1) == 12);

enum class ConversionEvent : uint32_t {
    Rejected = 0, Copied = 1, Failed = 2, Expired = 3, Superseded = 4, Early = 5, OtherHeld = 6, Acquire = 7
};
struct ConversionState { bool invalid, early_swap; };
struct PresentationStats;
enum class CopyResult : uint8_t;
struct CopyTiming;
static_assert(sizeof(ConversionEvent) == 4 && sizeof(ConversionState) == 2 && alignof(ConversionState) == 1);
static_assert(offsetof(ConversionState, early_swap) == 1);
static_assert(sizeof(ScanoutOutput) == 16 && alignof(ScanoutOutput) == 4);

namespace scanout {
struct Rect;
struct Canvas;
struct Image;
struct SoftwareFrame;
struct SoftwarePlane;
}
namespace hvs { struct Plane; }
namespace cursor { struct Update; struct Shape; }
namespace tint {
struct Matrix;
enum class Request : uint32_t { bad, zero, set };
static_assert(sizeof(Request) == 4 && alignof(Request) == 4);
static_assert(uint32_t(Request::bad) == 0 && uint32_t(Request::zero) == 1 && uint32_t(Request::set) == 2);
struct Colors;
struct Light;
struct DisplayTint;
struct Displays;
struct Again;
enum class Wait : uint32_t { found, closed, interrupted };
struct WaitCallbacks {
    bool (*owned)(void *) noexcept;
    bool (*on)(uint32_t) noexcept;
    uint64_t (*activity)(uint32_t, uint32_t *) noexcept;
    uint64_t (*now)() noexcept;
    bool (*sleep)(bool) noexcept;
};
static_assert(sizeof(Wait) == 4 && alignof(Wait) == 4);
static_assert(uint32_t(Wait::found) == 0 && uint32_t(Wait::closed) == 1 && uint32_t(Wait::interrupted) == 2);
static_assert(sizeof(WaitCallbacks) == 40 && alignof(WaitCallbacks) == 8);
static_assert(offsetof(WaitCallbacks, owned) == 0 && offsetof(WaitCallbacks, on) == 8);
static_assert(offsetof(WaitCallbacks, activity) == 16 && offsetof(WaitCallbacks, now) == 24);
static_assert(offsetof(WaitCallbacks, sleep) == 32);
}

struct RowAccess {
    uint32_t (*read)(const uint32_t *) noexcept;
    void (*write)(uint32_t *, uint32_t) noexcept;
    void (*copy32)(uint32_t *, const uint32_t *, uint32_t, uint32_t) noexcept;
    void (*copy64)(uint64_t *, const uint64_t *, uint32_t, uint64_t) noexcept;
    void (*clear32)(volatile uint32_t *, uint32_t, uint32_t) noexcept;
    void (*clear64)(volatile uint64_t *, uint32_t, uint64_t) noexcept;
};
static_assert(sizeof(RowAccess) == 48 && alignof(RowAccess) == 8);
static_assert(offsetof(RowAccess, read) == 0 && offsetof(RowAccess, write) == 8);
static_assert(offsetof(RowAccess, copy32) == 16 && offsetof(RowAccess, copy64) == 24);
static_assert(offsetof(RowAccess, clear32) == 32 && offsetof(RowAccess, clear64) == 40);

extern "C" {
bool pectin_scanout_boot_frame(const scanout::Canvas *target, const scanout::Image *source,
                               const RowAccess *access) noexcept;
bool pectin_scanout_paint(const scanout::Canvas *target, const scanout::Image *source, const RowAccess *access,
                          scanout::SoftwareFrame *frame, const scanout::SoftwarePlane *plane) noexcept;
void pectin_scanout_software(const uint32_t *words, uint32_t bytes, scanout::SoftwareFrame *frame) noexcept;
void pectin_scanout_inset(scanout::Rect area, uint32_t width, uint32_t height, scanout::Rect *out) noexcept;
void pectin_scanout_layout(uint32_t w, uint32_t h, Raster output, uint32_t capacity, bool direct, Raster *out) noexcept;
bool pectin_scanout_scaled(Raster raster, Raster output) noexcept;
void pectin_scanout_destination(const uint32_t *record, uint32_t layer, scanout::Rect *out) noexcept;
Latch pectin_scanout_latch(bool later, uint32_t channel, uint32_t list_base, uint64_t address,
                           uint32_t armed_frame, uint32_t (*read)(uint32_t) noexcept) noexcept;
ScanoutArm pectin_scanout_arm(uint32_t index, uint64_t firmware, uint64_t second, uint32_t ptr0) noexcept;
uint32_t pectin_scanout_coefficient(uint32_t i) noexcept;
void pectin_scanout_desktop(
    hvs::Plane *plane, const uint32_t *base, Raster source, ScanoutOutput output, scanout::Rect area) noexcept;
void pectin_scanout_cursor_plane(
    hvs::Plane *plane, scanout::Rect rect, scanout::Rect source, ScanoutOutput output,
    uint64_t address, uint32_t control) noexcept;
uint32_t pectin_scanout_row_bytes(uint32_t width) noexcept;
void pectin_scanout_cursor_upload(const cursor::Shape *shape, const uint32_t *shadow, volatile uint32_t *bank,
                                  uint32_t white, const tint::Light *tint) noexcept;
void pectin_scanout_cursor_read(const uint32_t *words, cursor::Update *out) noexcept;
bool pectin_scanout_accepts(const cursor::Update *cursor, Raster image, uint64_t bytes, uint32_t format) noexcept;
uint32_t pectin_scanout_cursor_refresh(cursor::Shape *shape, uint32_t *shadow, const cursor::Update *cursor,
                                      const uint8_t *pixels, uint32_t pitch,
                                      uint32_t (*read)(const uint8_t *, uint64_t) noexcept) noexcept;
uint32_t pectin_scanout_available(const uint32_t *images, uint32_t live, uint32_t pending) noexcept;
uint64_t pectin_scanout_observe(uint64_t armed, uint64_t *confirmed, uint64_t *uncertain,
                                 bool arm, bool observed) noexcept;
void pectin_scanout_snapshot(const PresentationStats *stats, PresentationStats *out) noexcept;
bool pectin_scanout_conversion(ConversionState *state, const PresentationStats *stats, ConversionEvent event) noexcept;
void pectin_scanout_rejection(ConversionState *state, const PresentationStats *stats, CopyResult reason,
                              uint64_t present, uint64_t acquire, CopyTiming waits, uint64_t total,
                              bool before_acquire) noexcept;
void pectin_scanout_finish(ConversionState *state, const PresentationStats *stats, bool current, uint32_t draw) noexcept;
uint64_t pectin_scanout_sleep_us(uint32_t left, uint64_t remaining) noexcept;
uint32_t pectin_scanout_woke(uint32_t left, bool interrupt) noexcept;
uint32_t pectin_scanout_begin(SwapReceipts *receipts) noexcept;
bool pectin_scanout_claim(SwapReceipts *receipts, uint64_t ticket) noexcept;
void pectin_scanout_complete(SwapReceipts *receipts, uint32_t ticket) noexcept;
bool pectin_scanout_ready(const SwapReceipts *receipts, uint64_t ticket, uint64_t mode) noexcept;
uint32_t pectin_scanout_open(AwaitedSwaps *swaps, uint32_t surface) noexcept;
bool pectin_scanout_defer(AwaitedSwaps *swaps, uint32_t surface, uint32_t display) noexcept;
uint32_t pectin_scanout_displays(const AwaitedSwaps *swaps, uint32_t surface) noexcept;
bool pectin_scanout_waiting(const AwaitedSwaps *swaps, uint32_t ticket) noexcept;
bool pectin_scanout_close(AwaitedSwaps *swaps, uint32_t ticket, uint32_t *displays) noexcept;
void pectin_scanout_swapped(SurfaceDisplays *known, uint32_t surface, uint32_t display) noexcept;
uint32_t pectin_scanout_find(const SurfaceDisplays *known, uint32_t surface) noexcept;
void pectin_scanout_console(IOService *platform, PE_Video *video,
                            int32_t (*request)(IOService *, PE_Video *, uint32_t)) noexcept;
void pectin_scanout_console_stop(void (*release)(uint32_t) noexcept) noexcept;
tint::Request pectin_scanout_matrix(uint64_t location, const void *data, uint32_t bytes, tint::Matrix *out) noexcept;
tint::Request pectin_scanout_filter(const void *data, uint32_t bytes, tint::Matrix *out) noexcept;
bool pectin_scanout_contrast(const void *data, uint32_t bytes, uint32_t *out) noexcept;
void pectin_scanout_light(const tint::Colors *colors, tint::Light *out) noexcept;
bool pectin_scanout_give_matrix(
    tint::Displays *displays, uint32_t which, uint32_t source, const tint::Matrix *matrix,
    uintptr_t client, uint64_t now) noexcept;
bool pectin_scanout_give_tone(
    tint::Displays *displays, uint32_t which, uint32_t source, uint32_t value, uintptr_t client, uint64_t now) noexcept;
bool pectin_scanout_leave(tint::Displays *displays, uint32_t which, uintptr_t client, uint64_t now) noexcept;
void pectin_scanout_show(tint::DisplayTint *display, uint32_t surface, uint32_t id, uint64_t now) noexcept;
void pectin_scanout_drawn(tint::Displays *displays, uint32_t surface) noexcept;
bool pectin_scanout_may_draw_again(const tint::DisplayTint *display, const AwaitedSwaps *swaps,
                                   uint32_t surface) noexcept;
bool pectin_scanout_waiting_for_job(uint32_t state, uint64_t sequence, const uint64_t *waited) noexcept;
tint::Wait pectin_scanout_tint_wait(const tint::Displays *displays, const AwaitedSwaps *swaps,
                                   const uint32_t (*given_up)[2], uint32_t *which, void *task,
                                   const tint::WaitCallbacks *callbacks) noexcept;
bool pectin_scanout_free(uint32_t state, uint64_t age) noexcept;
bool pectin_scanout_waits(const tint::Again *again, uint32_t state, uint64_t age) noexcept;
void pectin_scanout_swap(tint::Again *again, uint32_t surface, uint32_t own) noexcept;
uint32_t pectin_scanout_end(tint::Again *again) noexcept;
}

} // namespace pectin::display
