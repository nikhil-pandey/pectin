#include "hdmi_audio_bcm2712.hpp"
#include "hdmi_audio_format.hpp"
#include "hdmi_sink.hpp"
#include "uart_log.hpp"
#ifdef PECTIN_CPP_REFERENCE
#include "volume.hpp"
#else
#include "../../crates/driver-audio/native/volume.hpp"
#endif
#include "vma2_kpi.hpp"

namespace pectin::hdmi_audio {
namespace {

// Kernel.framework IOAudioTypes.h, with Darwin ARM64 alignment.
struct AudioFormat {
    uint32_t channels, format, representation;
    uint8_t depth, width, alignment, byte_order, mixable;
    uint32_t driver_tag;
};
struct SampleRate {
    uint32_t whole, fraction;
};
struct FormatExtension;
struct AudioDevice;
struct AudioEngine;
struct AudioEngineUserClient;
struct AudioStream;
struct AudioControl;
struct IOWorkLoop;
struct IOEventSource;
struct IOTimerEventSource;
using AudioIoFunction = IOReturn (*)(const void *, void *, uint32_t, uint32_t, const AudioFormat *, AudioStream *);
using ValueAction = IOReturn (*)(OSObject *, AudioControl *, int32_t, int32_t);
using TimerAction = void (*)(OSObject *, IOTimerEventSource *);
static_assert(sizeof(AudioFormat) == 24 && offsetof(AudioFormat, driver_tag) == 20);
static_assert(sizeof(SampleRate) == 8);

#ifndef PECTIN_CPP_REFERENCE
static_assert(alignof(AudioFormat) == 4 && alignof(SampleRate) == 4);
static_assert(offsetof(AudioFormat, channels) == 0 && offsetof(AudioFormat, format) == 4);
static_assert(offsetof(AudioFormat, representation) == 8 && offsetof(AudioFormat, depth) == 12);
static_assert(offsetof(AudioFormat, width) == 13 && offsetof(AudioFormat, alignment) == 14);
static_assert(offsetof(AudioFormat, byte_order) == 15 && offsetof(AudioFormat, mixable) == 16);
static_assert(offsetof(SampleRate, whole) == 0 && offsetof(SampleRate, fraction) == 4);
struct AvailableFormat {
    AudioFormat format;
    SampleRate rate;
};
enum class FormatChange : uint8_t { Unsupported, Unchanged, Busy, Apply };
struct FrameProgress {
    bool advanced, wrapped;
    uint64_t elapsed_ns;
};
struct WatchdogSample {
    uint64_t now, last_progress, stall_interval;
    bool present;
};
static_assert(sizeof(FrameProgress) == 16 && alignof(FrameProgress) == 8);
static_assert(offsetof(FrameProgress, advanced) == 0 && offsetof(FrameProgress, wrapped) == 1);
static_assert(offsetof(FrameProgress, elapsed_ns) == 8);
static_assert(sizeof(WatchdogSample) == 32 && alignof(WatchdogSample) == 8);
static_assert(offsetof(WatchdogSample, now) == 0 && offsetof(WatchdogSample, last_progress) == 8);
static_assert(offsetof(WatchdogSample, stall_interval) == 16 && offsetof(WatchdogSample, present) == 24);
static_assert(sizeof(AvailableFormat) == 32 && alignof(AvailableFormat) == 4);
static_assert(offsetof(AvailableFormat, format) == 0 && offsetof(AvailableFormat, rate) == 24);
static_assert(kMaxChannels == 8);
extern "C" AudioFormat pectin_audio_format(StreamFormat) noexcept;
extern "C" uint32_t pectin_audio_next_format(const PcmRate *, LpcmRates, uint32_t cursor, AvailableFormat *) noexcept;
extern "C" uint32_t pectin_audio_clip_frame(const uint8_t *mix, uint8_t *pcm, uint32_t channels, uint8_t depth,
                                            uint32_t applied, uint32_t target, int32_t samples[kMaxChannels]) noexcept;
extern "C" FormatChange pectin_audio_change(const PcmRate *, LpcmRates, StreamFormat *,
                                           const AudioFormat *, const SampleRate *, bool timer_armed) noexcept;
extern "C" FrameProgress pectin_audio_progress(bool valid, uint32_t previous, uint32_t frame, uint32_t hz) noexcept;
extern "C" uint32_t pectin_audio_watchdog_ms(bool irq, const WatchdogSample *) noexcept;
extern "C" bool pectin_audio_valid_buffer(const AudioFormat *, StreamFormat, uint32_t, uint32_t) noexcept;
extern "C" uint32_t pectin_audio_speaker_channels(LpcmRates) noexcept;
#endif

extern "C" {
extern const OSMetaClass kpi_gMetaClass_IOAudioDevice;
extern const OSMetaClass kpi_gMetaClass_IOAudioEngine;
extern const OSMetaClass kpi_gMetaClass_IOAudioStream;
extern const uint64_t kpi_vtable_IOAudioDevice[];
extern const uint64_t kpi_vtable_IOAudioEngine[];
uint32_t kpi_OSMetaClass_getClassSize(const OSMetaClass *);
void kpi_IOService_detach(IOService *, IOService *);
uint64_t kpi_mach_absolute_time();
void kpi_IOAudioDevice_ctor(AudioDevice *, const OSMetaClass *);
void kpi_IOAudioDevice_dtor(AudioDevice *);
bool kpi_IOAudioDevice_init(AudioDevice *, OSDictionary *);
bool kpi_IOAudioDevice_start(AudioDevice *, IOService *);
bool kpi_IOAudioDevice_initHardware(AudioDevice *, IOService *);
uint32_t kpi_IOAudioDevice_getPowerState(AudioDevice *);
uint32_t kpi_IOAudioDevice_getPendingPowerState(AudioDevice *);
void kpi_IOAudioDevice_setDeviceName(AudioDevice *, const char *);
void kpi_IOAudioDevice_setManufacturerName(AudioDevice *, const char *);
void kpi_IOAudioDevice_setDeviceModelName(AudioDevice *, const char *);
void kpi_IOAudioDevice_setDeviceTransportType(AudioDevice *, uint32_t);
IOReturn kpi_IOAudioDevice_activateAudioEngine(AudioDevice *, AudioEngine *);
IOTimerEventSource *kpi_IOTimerEventSource_create(uint32_t, OSObject *, TimerAction);
IOReturn kpi_IOTimerEventSource_setTimeoutMS(IOTimerEventSource *, uint32_t);
void kpi_IOTimerEventSource_cancelTimeout(IOTimerEventSource *);
IOReturn kpi_IOWorkLoop_addEventSource(IOWorkLoop *, IOEventSource *);
IOReturn kpi_IOWorkLoop_removeEventSource(IOWorkLoop *, IOEventSource *);
void kpi_IOAudioEngine_ctor(AudioEngine *, const OSMetaClass *);
void kpi_IOAudioEngine_dtor(AudioEngine *);
void kpi_IOAudioEngine_free(AudioEngine *);
bool kpi_IOAudioEngine_init(AudioEngine *, OSDictionary *);
bool kpi_IOAudioEngine_initHardware(AudioEngine *, IOService *);
uint32_t kpi_IOAudioEngine_getState(AudioEngine *);
IOWorkLoop *kpi_IOAudioEngine_getWorkLoop(const AudioEngine *);
void kpi_IOAudioEngine_stop(AudioEngine *, IOService *);
IOReturn kpi_IOAudioEngine_startAudioEngine(AudioEngine *);
IOReturn kpi_IOAudioEngine_stopAudioEngine(AudioEngine *);
IOReturn kpi_IOAudioEngine_incrementActiveUserClients(AudioEngine *);
IOReturn kpi_IOAudioEngine_decrementActiveUserClients(AudioEngine *);
IOReturn kpi_IOAudioEngine_startClient(AudioEngine *, AudioEngineUserClient *);
void kpi_IOAudioEngine_setSampleRate(AudioEngine *, const SampleRate *);
IOReturn kpi_IOAudioEngine_pauseAudioEngine(AudioEngine *);
IOReturn kpi_IOAudioEngine_resumeAudioEngine(AudioEngine *);
void kpi_IOAudioEngine_beginConfigurationChange(AudioEngine *);
void kpi_IOAudioEngine_completeConfigurationChange(AudioEngine *);
IOReturn kpi_IOAudioEngine_addAudioStream(AudioEngine *, AudioStream *);
void kpi_IOAudioEngine_setDescription(AudioEngine *, const char *);
void kpi_IOAudioEngine_setSampleOffset(AudioEngine *, uint32_t);
void kpi_IOAudioEngine_setNumSampleFramesPerBuffer(AudioEngine *, uint32_t);
void kpi_IOAudioEngine_takeTimeStamp(AudioEngine *, bool, uint64_t *);
IOReturn kpi_IOAudioEngine_eraseOutputSamples(AudioEngine *, const void *, void *, uint32_t, uint32_t,
                                             const AudioFormat *, AudioStream *);
AudioStream *kpi_IOAudioStream_alloc(const OSMetaClass *);
bool kpi_IOAudioStream_initWithAudioEngine(AudioStream *, AudioEngine *, uint32_t, uint32_t,
                                          const char *, OSDictionary *);
void kpi_IOAudioStream_setSampleBuffer(AudioStream *, void *, uint32_t);
void kpi_IOAudioStream_clearAvailableFormats(AudioStream *);
void kpi_IOAudioStream_addAvailableFormat(AudioStream *, const AudioFormat *, const SampleRate *,
                                         const SampleRate *, const AudioIoFunction *, uint32_t);
IOReturn kpi_IOAudioStream_setFormat(AudioStream *, const AudioFormat *, bool);
AudioControl *kpi_IOAudioLevelControl_createVolumeControl(int32_t, int32_t, int32_t, int32_t, int32_t, uint32_t,
                                                         const char *, uint32_t, uint32_t);
AudioControl *kpi_IOAudioToggleControl_createMuteControl(bool, uint32_t, const char *, uint32_t, uint32_t);
void kpi_IOAudioControl_setValueChangeHandler(AudioControl *, ValueAction, OSObject *);
IOReturn kpi_IOAudioEngine_addDefaultAudioControl(AudioEngine *, AudioControl *);
}

#ifdef PECTIN_CPP_REFERENCE
constexpr uint32_t kLinearPcm = 0x6c70636d;  // 'lpcm'
constexpr uint32_t kSignedInt = 0x73696e74; // 'sint'
#endif
constexpr uint32_t kHdmiTransport = 0x68646d69; // 'hdmi'
constexpr uint32_t kDirectionOutput = 0;
constexpr uint32_t kControlOutput = 0x6f757470; // 'outp'
constexpr uint32_t kControlAllChannels = 0;
constexpr char kControlAllChannelsName[] = "All Channels";
constexpr char kSpeakersKey[] = "IOAudioEngineOutputChannelLayout";
constexpr uint32_t kPcmBytes = kRingFrames * kMaxChannels * sizeof(int32_t);
constexpr uint32_t kPcmAllocation = (kPcmBytes + kHostPageSize - 1) & ~(kHostPageSize - 1);
constexpr uint32_t kDeviceSize = 0xe0;
constexpr uint32_t kEngineSize = 0x118;
constexpr uint32_t kStreamSize = 0x150;
constexpr char kAudioFamily[] = "com.apple.iokit.IOAudioFamily";
// IOKit/IOReturn.h defines Offline as 0x2d7. Keep the existing shared
// alias out of this callback, since 0x2d9 means NotAttached.
constexpr IOReturn kPlaybackOffline = static_cast<IOReturn>(0xe00002d7u);
constexpr uint32_t kEngineStopped = 0;
constexpr uint32_t kTimerOnWorkLoop = 0xff; // kIOTimerEventSourceOptionsPriorityWorkLoop
#ifdef PECTIN_CPP_REFERENCE
constexpr uint32_t kWatchdogIntervalMs = 4;
#endif
constexpr uint64_t kStallIntervalNs = 64000000;

CustomMetaClass g_device_meta{}, g_engine_meta{};
AudioDevice *g_device;
AudioStream *g_stream;
IOBufferMemoryDescriptor *g_pcm_desc;
void *g_pcm;
uint64_t *g_device_vtable, *g_engine_vtable;
uint32_t g_running, g_frame;
LpcmRates g_rates;
StreamFormat g_format;
uint32_t g_last_polled_frame;
uint64_t g_last_progress, g_stall_interval;
IOTimerEventSource *g_watchdog, *g_refresh;
bool g_timer_armed, g_restart_after_fault;
// macOS remembers the volume of each output and sets it after startup.
uint32_t g_volume = volume::kUnity, g_muted, g_applied_gain = volume::kUnity;

template <typename Object>
void release(Object *object) noexcept {
    if (object) kpi_OSObject_release(reinterpret_cast<const OSObject *>(object));
}

OSObject *no_factory(const OSMetaClass *) noexcept { return nullptr; }
const OSMetaClass *device_meta(AudioDevice *) noexcept { return g_device_meta.as_meta(); }
const OSMetaClass *engine_meta(AudioEngine *) noexcept { return g_engine_meta.as_meta(); }

void destroy_device(AudioDevice *device) noexcept {
    kpi_IOAudioDevice_dtor(device);
    kpi_IOFreeData(device, kDeviceSize);
}

void destroy_engine(AudioEngine *engine) noexcept {
    kpi_IOAudioEngine_dtor(engine);
    kpi_IOFreeData(engine, kEngineSize);
}

IOReturn add_timer(AudioEngine *engine, TimerAction action, IOTimerEventSource *&out) noexcept {
    if (out) return kIOReturnSuccess;
    auto *loop = kpi_IOAudioEngine_getWorkLoop(engine);
    if (!loop) return kIOReturnNoResources;
    auto *timer = kpi_IOTimerEventSource_create(kTimerOnWorkLoop, reinterpret_cast<OSObject *>(engine), action);
    if (!timer) return kIOReturnNoMemory;
    const IOReturn ret = kpi_IOWorkLoop_addEventSource(loop, reinterpret_cast<IOEventSource *>(timer));
    if (ret == kIOReturnSuccess) out = timer;
    else release(timer);
    return ret;
}

void remove_timer(AudioEngine *engine, IOTimerEventSource *&timer) noexcept {
    if (!timer) return;
    kpi_IOTimerEventSource_cancelTimeout(timer);
    auto *loop = kpi_IOAudioEngine_getWorkLoop(engine);
    (void)kpi_IOWorkLoop_removeEventSource(loop, reinterpret_cast<IOEventSource *>(timer));
    release(timer);
    timer = nullptr;
}

void release_timers(AudioEngine *engine) noexcept {
    set_sink_callback(nullptr, nullptr);
    remove_timer(engine, g_refresh);
    remove_timer(engine, g_watchdog);
    g_timer_armed = false;
}

void stop_service(AudioEngine *engine, IOService *provider) noexcept {
    release_timers(engine);
    kpi_IOAudioEngine_stop(engine, provider);
}

void free_engine(AudioEngine *engine) noexcept {
    release_timers(engine);
    // Let IOAudioFamily release the IOAudioStream before discarding its PCM buffer.
    kpi_IOAudioEngine_free(engine);
    g_stream = nullptr;
    g_pcm = nullptr;
    release(g_pcm_desc);
    g_pcm_desc = nullptr;
}

#ifdef PECTIN_CPP_REFERENCE
// Samples of 20 and 24 bits fill the high bits of a 32-bit word.
constexpr AudioFormat audio_format(const StreamFormat &format) noexcept {
    const uint8_t width = format.bits == 16 ? 16 : 32;
    return {format.channels, kLinearPcm, kSignedInt, format.bits, width, 1, 1, 1, 0};
}

bool matches(const AudioFormat &format, const StreamFormat &stream) noexcept {
    const AudioFormat expected = audio_format(stream);
    return format.channels == expected.channels && format.format == expected.format &&
           format.representation == expected.representation && format.depth == expected.depth &&
           format.width == expected.width && format.alignment == expected.alignment &&
           format.byte_order == expected.byte_order && format.mixable == expected.mixable;
}
#else
AudioFormat audio_format(const StreamFormat &format) noexcept {
    return pectin_audio_format(format);
}
#endif

IOReturn format_changed(AudioEngine *, AudioStream *, const AudioFormat *format,
                        const SampleRate *rate) noexcept {
    StreamFormat next = g_format;
#ifndef PECTIN_CPP_REFERENCE
    switch (pectin_audio_change(kPcmRates, g_rates, &next, format, rate, g_timer_armed)) {
        case FormatChange::Unsupported: return kIOReturnUnsupported;
        case FormatChange::Unchanged: return kIOReturnSuccess;
        case FormatChange::Busy: return kIOReturnBusy;
        case FormatChange::Apply: break;
    }
#else
    if (format) {
        next.channels = static_cast<uint8_t>(format->channels);
        next.bits = format->depth;
        if (!matches(*format, next)) return kIOReturnUnsupported;
    }
    if (rate) {
        if (rate->fraction != 0) return kIOReturnUnsupported;
        next.hz = rate->whole;
    }
    if (!supported_format(g_rates, next)) return kIOReturnUnsupported;
    if (next == g_format) return kIOReturnSuccess;
    // IOAudioFamily pauses the engine before changing its format.
    if (g_timer_armed) return kIOReturnBusy;
#endif
    g_format = next;
    return kIOReturnSuccess;
}

IOReturn format_changed_extended(AudioEngine *engine, AudioStream *stream, const AudioFormat *format,
                                 const FormatExtension *, const SampleRate *rate) noexcept {
    return format_changed(engine, stream, format, rate);
}

bool valid_buffer(void *pcm, uint32_t first, uint32_t count,
                  const AudioFormat *format, AudioStream *stream) noexcept {
#ifndef PECTIN_CPP_REFERENCE
    return pcm == g_pcm && stream == g_stream && format &&
           pectin_audio_valid_buffer(format, g_format, first, count);
#else
    return pcm == g_pcm && stream == g_stream && format && matches(*format, g_format) &&
           first < kRingFrames && count <= kRingFrames - first;
#endif
}

IOReturn clip(AudioEngine *, const void *mix, void *pcm, uint32_t first, uint32_t count,
              const AudioFormat *format, AudioStream *stream) noexcept {
    if (!mix || !valid_buffer(pcm, first, count, format, stream)) return kIOReturnBadArgument;
    const auto *bits = static_cast<const uint8_t *>(mix);
    const uint32_t gain = __atomic_load_n(&g_muted, __ATOMIC_RELAXED) ? 0 : __atomic_load_n(&g_volume, __ATOMIC_RELAXED);
    for (uint32_t frame = first; frame < first + count; ++frame) {
#ifdef PECTIN_CPP_REFERENCE
        g_applied_gain = volume::approach(g_applied_gain, gain);
        int32_t samples[kMaxChannels]{};
        for (uint32_t channel = 0; channel < format->channels; ++channel) {
            const uint32_t index = frame * format->channels + channel;
            uint32_t word;
            mem_copy(&word, bits + index * sizeof(word), sizeof(word));
            const int32_t sample = volume::to_pcm(word, g_applied_gain, format->depth);
            samples[channel] = sample << (24 - format->depth);
            if (format->width == 16) static_cast<int16_t *>(pcm)[index] = static_cast<int16_t>(sample);
            else static_cast<int32_t *>(pcm)[index] = sample << (32 - format->depth);
        }
        write_frame(frame, samples);
#else
        const uint32_t index = frame * format->channels;
        const auto *input = bits + index * sizeof(uint32_t);
        auto *output = static_cast<uint8_t *>(pcm) + index * (format->width / 8);
        int32_t samples[kMaxChannels]{};
        g_applied_gain = pectin_audio_clip_frame(input, output, format->channels, format->depth,
                                                 g_applied_gain, gain, samples);
        write_frame(frame, samples);
#endif
    }
    write_barrier();
    return kIOReturnSuccess;
}

IOReturn erase(AudioEngine *engine, const void *mix, void *pcm, uint32_t first, uint32_t count,
               const AudioFormat *format, AudioStream *stream) noexcept {
    if (!valid_buffer(pcm, first, count, format, stream)) return kIOReturnBadArgument;
    const IOReturn ret = kpi_IOAudioEngine_eraseOutputSamples(engine, mix, pcm, first, count, format, stream);
    if (ret != kIOReturnSuccess) return ret;
    constexpr int32_t silence[kMaxChannels]{};
    for (uint32_t frame = first; frame < first + count; ++frame) write_frame(frame, silence);
    write_barrier();
    return kIOReturnSuccess;
}

void stop_failed_stream(AudioEngine *engine, const char *why, bool hdmi_active) noexcept {
    __atomic_store_n(&g_running, 0, __ATOMIC_RELEASE);
    g_restart_after_fault = true;
    log_transport_state(hdmi_active);
    vlog("[pectin:audio] watchdog: %s, last frame=%u\n", why, g_last_polled_frame);
    // On the engine's work loop, use IOAudioFamily's stop path. It cancels
    // this timer via performAudioEngineStop, then updates state and notifies HAL.
    const IOReturn ret = kpi_IOAudioEngine_stopAudioEngine(engine);
    vlog("[pectin:audio] watchdog stopAudioEngine rc=0x%08x engine=%u\n",
         ret, kpi_IOAudioEngine_getState(engine));
}

void on_dma_wrap(void *ctx, uint64_t ts) noexcept {
    if (__atomic_load_n(&g_running, __ATOMIC_ACQUIRE) == 0) return;
    auto *engine = static_cast<AudioEngine *>(ctx);
    __atomic_store_n(&g_last_progress, ts, __ATOMIC_RELAXED);
    kpi_IOAudioEngine_takeTimeStamp(engine, true, &ts);
}

void timer_tick(OSObject *target, IOTimerEventSource *timer) noexcept {
    if (__atomic_load_n(&g_running, __ATOMIC_ACQUIRE) == 0) return;
    auto *engine = reinterpret_cast<AudioEngine *>(target);
    const uint64_t now = kpi_mach_absolute_time();
    uint32_t frame = g_last_polled_frame;
    const bool present = link_ok() && link_clock_unchanged();
#ifndef PECTIN_CPP_REFERENCE
    const bool valid = present && dma_frame(frame);
    const auto progress = pectin_audio_progress(valid, g_last_polled_frame, frame, g_format.hz);
    if (progress.advanced) {
        __atomic_store_n(&g_last_progress, now, __ATOMIC_RELAXED);
        if (!irq_active() && progress.wrapped) {
            uint64_t elapsed = 0;
            kpi_nanoseconds_to_absolutetime(progress.elapsed_ns, &elapsed);
#else
    const bool advanced = present && dma_frame(frame) && frame != g_last_polled_frame;
    if (advanced) {
        __atomic_store_n(&g_last_progress, now, __ATOMIC_RELAXED);
        if (!irq_active() && frame < g_last_polled_frame) {
            uint64_t elapsed = 0;
            kpi_nanoseconds_to_absolutetime(static_cast<uint64_t>(frame) * 1000000000ULL / g_format.hz, &elapsed);
#endif
            uint64_t timestamp = now >= elapsed ? now - elapsed : now;
            kpi_IOAudioEngine_takeTimeStamp(engine, true, &timestamp);
        }
        g_last_polled_frame = frame;
        __atomic_store_n(&g_frame, frame, __ATOMIC_RELAXED);
    }
    const uint64_t last_prog = __atomic_load_n(&g_last_progress, __ATOMIC_RELAXED);
#ifndef PECTIN_CPP_REFERENCE
    const WatchdogSample sample{now, last_prog, g_stall_interval, present};
    const uint32_t interval_ms = pectin_audio_watchdog_ms(irq_active(), &sample);
    if (!interval_ms) {
#else
    if (!present || (now > last_prog && now - last_prog >= g_stall_interval)) {
#endif
        stop_failed_stream(engine, present ? "DMA position stalled" : "HDMI link changed", present);
        return;
    }
#ifdef PECTIN_CPP_REFERENCE
    const uint32_t interval_ms = irq_active() ? 100u : kWatchdogIntervalMs;
#endif
    if (kpi_IOTimerEventSource_setTimeoutMS(timer, interval_ms) != kIOReturnSuccess) {
        stop_failed_stream(engine, "could not rearm watchdog", present);
    }
}

uint32_t current_frame(AudioEngine *) noexcept {
    uint32_t frame;
    if (__atomic_load_n(&g_running, __ATOMIC_ACQUIRE) != 0 && dma_frame(frame)) return frame;
    return __atomic_load_n(&g_frame, __ATOMIC_RELAXED);
}

bool high_res_intervals(AudioEngine *) noexcept { return false; }

IOReturn start_client(AudioEngine *engine, AudioEngineUserClient *client) noexcept {
    const uint32_t state = kpi_IOAudioEngine_getState(engine);
    const uint32_t power = kpi_IOAudioDevice_getPowerState(g_device);
    const uint32_t pending = kpi_IOAudioDevice_getPendingPowerState(g_device);
    vlog("[pectin:audio] startClient: engine=%u power=%u pending=%u\n", state, power, pending);
    const IOReturn rc = kpi_IOAudioEngine_startClient(engine, client);
    vlog("[pectin:audio] startClient rc=0x%08x\n", rc);
    return rc;
}

IOReturn increment_active_clients(AudioEngine *engine) noexcept {
    if (g_restart_after_fault && kpi_IOAudioEngine_getState(engine) != kEngineStopped) return kPlaybackOffline;
    IOReturn ret = kpi_IOAudioEngine_incrementActiveUserClients(engine);
    if (ret != kIOReturnSuccess || !g_restart_after_fault) return ret;
    // If any earlier clients are still online, the native increment does
    // not start a stopped engine. Restart here and roll back this client on failure.
    ret = kpi_IOAudioEngine_startAudioEngine(engine);
    if (ret != kIOReturnSuccess) (void)kpi_IOAudioEngine_decrementActiveUserClients(engine);
    return ret;
}

IOReturn start_engine(AudioEngine *engine) noexcept {
    vlog("[pectin:audio] performAudioEngineStart: PCM=%u Hz %u ch %u bit timer=%u\n",
         g_format.hz, g_format.channels, g_format.bits, g_timer_armed ? 1u : 0u);
    if (g_timer_armed) return kIOReturnBusy;
    if (const IOReturn ret = add_timer(engine, timer_tick, g_watchdog); ret != kIOReturnSuccess) return ret;
    g_last_polled_frame = 0;
    __atomic_store_n(&g_frame, 0, __ATOMIC_RELAXED);
    mem_zero(g_pcm, kPcmBytes);
    set_wrap_callback(on_dma_wrap, engine);
    if (!start(g_format)) return kPlaybackOffline;
    kpi_IOAudioEngine_takeTimeStamp(engine, false, nullptr);
    g_last_progress = kpi_mach_absolute_time();
    kpi_nanoseconds_to_absolutetime(kStallIntervalNs, &g_stall_interval);
#ifdef PECTIN_CPP_REFERENCE
    const uint32_t interval_ms = irq_active() ? 100u : kWatchdogIntervalMs;
#else
    const uint32_t interval_ms = pectin_audio_watchdog_ms(irq_active(), nullptr);
#endif
    const IOReturn ret = kpi_IOTimerEventSource_setTimeoutMS(g_watchdog, interval_ms);
    if (ret != kIOReturnSuccess) {
        vlog("[pectin:audio] start rejected: could not arm DMA watchdog rc=0x%08x\n", ret);
        (void)stop();
        return ret;
    }
    g_timer_armed = true;
    g_restart_after_fault = false;
    __atomic_store_n(&g_running, 1, __ATOMIC_RELEASE);
    return kIOReturnSuccess;
}

IOReturn stop_engine(AudioEngine *) noexcept {
    __atomic_store_n(&g_running, 0, __ATOMIC_RELEASE);
    if (g_timer_armed) {
        kpi_IOTimerEventSource_cancelTimeout(g_watchdog);
        g_timer_armed = false;
    }
    return stop_transport() ? kIOReturnSuccess : kIOReturnIOError;
}

IOReturn volume_changed(OSObject *, AudioControl *, int32_t, int32_t level) noexcept {
    if (level < 0 || level > volume::kMaxLevel) return kIOReturnBadArgument;
    __atomic_store_n(&g_volume, volume::gain(level), __ATOMIC_RELAXED);
    return kIOReturnSuccess;
}

IOReturn mute_changed(OSObject *, AudioControl *, int32_t, int32_t muted) noexcept {
    __atomic_store_n(&g_muted, muted != 0 ? 1u : 0u, __ATOMIC_RELAXED);
    return kIOReturnSuccess;
}

bool add_control(AudioEngine *engine, AudioControl *control, ValueAction changed) noexcept {
    if (!control) return false;
    kpi_IOAudioControl_setValueChangeHandler(control, changed, reinterpret_cast<OSObject *>(engine));
    const bool ok = kpi_IOAudioEngine_addDefaultAudioControl(engine, control) == kIOReturnSuccess;
    release(control);
    return ok;
}

// HDMI has no volume of its own, so the driver scales the samples.
bool add_controls(AudioEngine *engine) noexcept {
    return add_control(engine, kpi_IOAudioLevelControl_createVolumeControl(
                           volume::kMaxLevel, 0, volume::kMaxLevel, volume::kMinDecibels, 0,
                           kControlAllChannels, kControlAllChannelsName, 0, kControlOutput), volume_changed) &&
           add_control(engine, kpi_IOAudioToggleControl_createMuteControl(
                           false, kControlAllChannels, kControlAllChannelsName, 1, kControlOutput), mute_changed);
}

void add_formats() noexcept {
#ifdef PECTIN_CPP_REFERENCE
    for (auto channels : hdmi_packets::kLpcmChannels)
        for (auto bits : hdmi_packets::kLpcmBits)
            for (const auto &rate : kPcmRates) {
                const StreamFormat format{rate.hz, channels, bits};
                if (!supported_format(g_rates, format)) continue;
                const AudioFormat available = audio_format(format);
                const SampleRate hz{rate.hz, 0};
                kpi_IOAudioStream_addAvailableFormat(g_stream, &available, &hz, &hz, nullptr, 0);
            }
#else
    uint32_t cursor = 0;
    AvailableFormat available;
    while ((cursor = pectin_audio_next_format(kPcmRates, g_rates, cursor, &available)) != 0) {
        kpi_IOAudioStream_addAvailableFormat(g_stream, &available.format, &available.rate, &available.rate, nullptr, 0);
    }
#endif
}

// The speaker of each channel, as numbered in IOAudioTypes.h.
void publish_speakers(AudioEngine *engine) noexcept {
    constexpr uint8_t labels[kMaxChannels] = {1, 2, 3, 4, 5, 6, 33, 34};
#ifndef PECTIN_CPP_REFERENCE
    const uint32_t channels = pectin_audio_speaker_channels(g_rates);
#else
    uint32_t channels = 2;
    for (size_t c = 0; c < sizeof(hdmi_packets::kLpcmChannels); ++c)
        for (auto rates : g_rates.rates[c])
            if (rates) channels = hdmi_packets::kLpcmChannels[c];
#endif
    auto *list = kpi_OSArray_withCapacity(channels);
    if (!list) return;
    for (uint32_t channel = 0; channel < channels; ++channel) {
        auto *label = kpi_OSNumber_withNumber(labels[channel], 32);
        if (label) (void)kpi_OSArray_setObject(list, label);
        release(label);
    }
    (void)kpi_IORegistryEntry_setPropObj(engine, kSpeakersKey, reinterpret_cast<OSObject *>(list));
    release(list);
}

bool select_format(AudioEngine *engine, const StreamFormat &format) noexcept {
    g_format = format;
    const SampleRate rate{format.hz, 0};
    const AudioFormat stream = audio_format(format);
    kpi_IOAudioEngine_setSampleRate(engine, &rate);
    return kpi_IOAudioStream_setFormat(g_stream, &stream, false) == kIOReturnSuccess;
}

// Another monitor or video mode can change what fits. Runs on the engine's work loop.
void refresh_formats(OSObject *target, IOTimerEventSource *) noexcept {
    LpcmRates rates;
    if (!g_stream || !offered_rates(rates) || rates == g_rates) return;
    auto *engine = reinterpret_cast<AudioEngine *>(target);
    kpi_IOAudioEngine_beginConfigurationChange(engine);
    g_rates = rates;
    kpi_IOAudioStream_clearAvailableFormats(g_stream);
    add_formats();
    publish_speakers(engine);
    if (!supported_format(rates, g_format)) {
        (void)kpi_IOAudioEngine_pauseAudioEngine(engine);
        if (!select_format(engine, default_format(rates)))
            klog("[pectin:audio] no format for the new video mode\n");
        (void)kpi_IOAudioEngine_resumeAudioEngine(engine);
    }
    kpi_IOAudioEngine_completeConfigurationChange(engine);
}

void on_sink_change(void *) noexcept {
    if (g_refresh) (void)kpi_IOTimerEventSource_setTimeoutMS(g_refresh, 1);
}

bool engine_init_hardware(AudioEngine *engine, IOService *provider) noexcept {
    if (!kpi_IOAudioEngine_initHardware(engine, provider)) return false;
    if (!offered_rates(g_rates)) return false;
    kpi_IOAudioEngine_setDescription(engine, sink_name());
    kpi_IOAudioEngine_setNumSampleFramesPerBuffer(engine, kRingFrames);
    // Give CoreAudio enough lead to stay ahead of the DMA read pointer and FIFO.
    kpi_IOAudioEngine_setSampleOffset(engine, kBlockFrames);
    g_pcm_desc = kpi_IOBufferMemoryDescriptor_withOptions(kIODirectionInOut, kPcmAllocation, kHostPageSize);
    if (!g_pcm_desc) return false;
    g_pcm = kpi_IOBufferMemoryDescriptor_getBytesNoCopy(g_pcm_desc);
    if (!g_pcm) return false;
    mem_zero(g_pcm, kPcmAllocation);
    auto *stream = kpi_IOAudioStream_alloc(&kpi_gMetaClass_IOAudioStream);
    if (!stream) return false;
    bool ok = kpi_IOAudioStream_initWithAudioEngine(stream, engine, kDirectionOutput, 1, sink_name(), nullptr);
    if (ok) {
        g_stream = stream;
        kpi_IOAudioStream_setSampleBuffer(stream, g_pcm, kPcmBytes);
        add_formats();
        publish_speakers(engine);
        ok = select_format(engine, default_format(g_rates)) &&
             kpi_IOAudioEngine_addAudioStream(engine, stream) == kIOReturnSuccess && add_controls(engine) &&
             add_timer(engine, refresh_formats, g_refresh) == kIOReturnSuccess;
    }
    if (ok) set_sink_callback(on_sink_change, nullptr);
    else g_stream = nullptr;
    release(stream);
    return ok;
}

bool device_init_hardware(AudioDevice *device, IOService *provider) noexcept {
    if (!kpi_IOAudioDevice_initHardware(device, provider)) return false;
    kpi_IOAudioDevice_setDeviceName(device, sink_name());
    kpi_IOAudioDevice_setManufacturerName(device, "Broadcom");
    kpi_IOAudioDevice_setDeviceModelName(device, controller_compatible());
    kpi_IOAudioDevice_setDeviceTransportType(device, kHdmiTransport);
    auto *engine = static_cast<AudioEngine *>(kpi_IOMallocData(kEngineSize));
    if (!engine) return false;
    mem_zero(engine, kEngineSize);
    kpi_IOAudioEngine_ctor(engine, g_engine_meta.as_meta());
    install_vptr(engine, g_engine_vtable);
    kpi_OSMetaClass_instanceConstructed(g_engine_meta.as_meta());
    const bool ok = kpi_IOAudioEngine_init(engine, nullptr) &&
                    kpi_IOAudioDevice_activateAudioEngine(device, engine) == kIOReturnSuccess;
    release(engine);
    return ok;
}

bool make_classes() noexcept {
    klog("[pectin:audio] IOAudioFamily before load: device=0x%x engine=0x%x stream=0x%x\n",
         kpi_OSMetaClass_getClassSize(&kpi_gMetaClass_IOAudioDevice),
         kpi_OSMetaClass_getClassSize(&kpi_gMetaClass_IOAudioEngine),
         kpi_OSMetaClass_getClassSize(&kpi_gMetaClass_IOAudioStream));
    // The kernel collection contains the classes even before the kext initializes them.
    const int load_rc = kpi_OSKextLoadKextWithIdentifier(kAudioFamily);
    const uint32_t device_size = kpi_OSMetaClass_getClassSize(&kpi_gMetaClass_IOAudioDevice);
    const uint32_t engine_size = kpi_OSMetaClass_getClassSize(&kpi_gMetaClass_IOAudioEngine);
    const uint32_t stream_size = kpi_OSMetaClass_getClassSize(&kpi_gMetaClass_IOAudioStream);
    klog("[pectin:audio] IOAudioFamily load rc=0x%x: device=0x%x engine=0x%x stream=0x%x\n",
         load_rc, device_size, engine_size, stream_size);
    if (load_rc != 0 || device_size != kDeviceSize || engine_size != kEngineSize ||
        stream_size != kStreamSize) return false;
    // Register the injected subclasses against their initialized parent kext.
    void *mod = kpi_OSMetaClass_preModLoad(kAudioFamily);
    if (!mod) {
        klog("[pectin:audio] IOAudioFamily preModLoad failed\n");
        return false;
    }
    const bool classes = g_device_meta.init("PectinBCM2712HDMIAudio", &kpi_gMetaClass_IOAudioDevice,
                                            kDeviceSize, no_factory) &&
                         g_engine_meta.init("PectinBCM2712HDMIAudioEngine", &kpi_gMetaClass_IOAudioEngine,
                                            kEngineSize, no_factory);
    const int post_rc = kpi_OSMetaClass_postModLoad(mod);
    klog("[pectin:audio] IOAudioFamily postModLoad rc=0x%x subclasses=%u\n", post_rc, classes ? 1u : 0u);
    if (post_rc != 0 || !classes) return false;
    g_device_vtable = clone_vtable(kpi_vtable_IOAudioDevice, kpi::kVtableSlotsIOAudioDevice);
    g_engine_vtable = clone_vtable(kpi_vtable_IOAudioEngine, kpi::kVtableSlotsIOAudioEngine);
    if (!g_device_vtable || !g_engine_vtable) {
        klog("[pectin:audio] IOAudioFamily vtable allocation failed\n");
        return false;
    }
    set_vslot(g_device_vtable, kpi::kSlotDtorD0, destroy_device);
    set_vslot(g_device_vtable, kpi::kSlotGetMetaClass, device_meta);
    set_vslot(g_device_vtable, kpi::kSlotAudioDeviceInitHardware, device_init_hardware);
    set_vslot(g_engine_vtable, kpi::kSlotDtorD0, destroy_engine);
    set_vslot(g_engine_vtable, kpi::kSlotFree, free_engine);
    set_vslot(g_engine_vtable, kpi::kSlotStop, stop_service);
    set_vslot(g_engine_vtable, kpi::kSlotGetMetaClass, engine_meta);
    set_vslot(g_engine_vtable, kpi::kSlotAudioEngineInitHardware, engine_init_hardware);
    set_vslot(g_engine_vtable, kpi::kSlotAudioCurrentFrame, current_frame);
    set_vslot(g_engine_vtable, kpi::kSlotAudioHiRes, high_res_intervals);
    set_vslot(g_engine_vtable, kpi::kSlotAudioStartEngine, start_engine);
    set_vslot(g_engine_vtable, kpi::kSlotAudioStartClient, start_client);
    set_vslot(g_engine_vtable, kpi::kSlotAudioIncrementClients, increment_active_clients);
    set_vslot(g_engine_vtable, kpi::kSlotAudioStopEngine, stop_engine);
    set_vslot(g_engine_vtable, kpi::kSlotAudioFormat, format_changed);
    set_vslot(g_engine_vtable, kpi::kSlotAudioFormatExtended, format_changed_extended);
    set_vslot(g_engine_vtable, kpi::kSlotAudioClip, clip);
    set_vslot(g_engine_vtable, kpi::kSlotAudioErase, erase);
    return true;
}

} // namespace

void register_device() noexcept {
    static bool attempted = false;
    if (!enabled() || __atomic_exchange_n(&attempted, true, __ATOMIC_ACQ_REL)) return;
    if (!prepare()) {
        klog("[pectin:audio] HDMI probe unavailable (boot sink, packet RAM or DMA channel)\n");
        return;
    }
    const char *hardware = controller_compatible();
    IOService *resources = kpi_IOService_getResourceService();
    if (!resources) {
        klog("[pectin:audio] IOResources unavailable\n");
        return;
    }
    if (!make_classes()) {
        klog("[pectin:audio] IOAudioFamily metaclasses unavailable\n");
        return;
    }
    auto *device = static_cast<AudioDevice *>(kpi_IOMallocData(kDeviceSize));
    if (!device) return;
    mem_zero(device, kDeviceSize);
    kpi_IOAudioDevice_ctor(device, g_device_meta.as_meta());
    install_vptr(device, g_device_vtable);
    kpi_OSMetaClass_instanceConstructed(g_device_meta.as_meta());
    auto *service = reinterpret_cast<IOService *>(device);
    if (!kpi_IOAudioDevice_init(device, nullptr) || !kpi_IOService_attach(service, resources)) {
        klog("[pectin:audio] IOAudioDevice init or attach failed\n");
        release(device);
        return;
    }
    kpi_IORegistryEntry_setName(service, "PectinBCM2712HDMIAudio", nullptr);
    kpi_IORegistryEntry_setPropStr(service, "compatible", hardware);
    kpi_IORegistryEntry_setPropStr(service, "PectinHDMIAudioPlaybackTrace", "direct-uart");
    const bool uart_ready = uartlog::ready();
    vlog("[pectin:audio] playback tracing: direct UART=%u\n", uart_ready ? 1u : 0u);
    g_device = device;
    if (!kpi_IOAudioDevice_start(device, resources)) {
        kpi_IOService_detach(service, resources);
        g_device = nullptr;
        release(device);
        klog("[pectin:audio] IOAudioFamily engine start failed\n");
        return;
    }
    kpi_IOService_registerService(service, 0);
    klog("[pectin:audio] %s: IOAudioFamily output for '%s' registered\n", hardware, sink_name());
}

} // namespace pectin::hdmi_audio
