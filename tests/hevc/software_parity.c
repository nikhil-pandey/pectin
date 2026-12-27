// Exercise software.h with the same dynamically resolved framework entry points
// for C and Rust. Keep pthreads real, including a callback on another thread.
#include "../../media/hevc/src/software.h"
#include <VideoToolbox/VideoToolbox.h>
#include <assert.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>

#define REFERENCE(name) extern __typeof__(name) reference_##name
REFERENCE(mhs_resolve);
REFERENCE(mhs_making);
REFERENCE(mhs_open);
REFERENCE(mhs_give);
REFERENCE(mhs_take);
REFERENCE(mhs_close);

struct implementation {
    bool (*resolve)(void);
    bool (*making)(void);
    struct mhs *(*open)(const struct kept *, CFDictionaryRef);
    void (*give)(struct mhs *, struct kept *, bool, bool);
    void *(*take)(struct mhs *, struct kept *, int32_t *);
    void (*close)(struct mhs *);
};
static const struct implementation *decoder;

enum scenario {
    BAD_FORMAT, BAD_SESSION, HARDWARE, UNKNOWN_PROPERTY,
    NORMAL, HIDDEN, BACKGROUND, ON_WAIT, NO_OUTPUT,
    BAD_BLOCK, BAD_SAMPLE, REFUSED, CALLBACK_THEN_REFUSED, HELD_BLOCK
};
static enum scenario scenario;
static struct kept *picture;
static VTDecompressionOutputCallbackRecord callback;
static CMBlockBufferCustomBlockSource owner;
static pthread_t worker;
static bool pending;

struct object { atomic_uint refs; };
static struct object specification, format, session, block, sample, image;
static struct object yes, no, enable, using_hardware, reset, attributes;
const CFTypeRef kCFBooleanTrue = &yes, kCFBooleanFalse = &no;
const unsigned char kCFTypeDictionaryKeyCallBacks = 1, kCFTypeDictionaryValueCallBacks = 2;
const CFStringRef kVTVideoDecoderSpecification_EnableHardwareAcceleratedVideoDecoder = &enable;
const CFStringRef kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder = &using_hardware;
const CFStringRef kCMSampleBufferAttachmentKey_ResetDecoderBeforeDecoding = &reset;

CFTypeRef CFRetain(CFTypeRef value) {
    struct object *o = (void *)value;
    atomic_fetch_add(&o->refs, 1);
    return value;
}

void CFRelease(CFTypeRef value) {
    struct object *o = (void *)value;
    unsigned before = atomic_fetch_sub(&o->refs, 1);
    assert(before);
    if (o == &block && before == 1) {
        struct kept *k = owner.refCon;
        owner.FreeBlock(k, k->data, k->size);
    }
}

CFDictionaryRef CFDictionaryCreate(CFTypeRef allocator, const void **keys, const void **values,
                                   ptrdiff_t count, const void *kc, const void *vc) {
    assert(!allocator && count == 1 && keys[0] == &enable && values[0] == &no);
    assert(kc == &kCFTypeDictionaryKeyCallBacks && vc == &kCFTypeDictionaryValueCallBacks);
    return CFRetain(&specification);
}

static const uint8_t vps[] = {64, 1, 0};
OSStatus CMVideoFormatDescriptionCreateFromHEVCParameterSets(
    CFTypeRef allocator, size_t n, const uint8_t *const *sets, const size_t *sizes,
    int length, CFDictionaryRef extensions, CMVideoFormatDescriptionRef *out) {
    assert(!decoder->making() && !allocator && !extensions && length == 1);
    assert(n == 1 && sizes[0] == sizeof vps && !memcmp(sets[0], vps, sizeof vps));
    if (scenario == BAD_FORMAT) return -1;
    *out = CFRetain(&format);
    return 0;
}

static void *check_factory(void *unused) {
    (void)unused;
    assert(!decoder->making());
    return NULL;
}

OSStatus VTDecompressionSessionCreate(CFTypeRef allocator, CMVideoFormatDescriptionRef f, CFDictionaryRef spec,
                                      CFDictionaryRef attrs, const VTDecompressionOutputCallbackRecord *record,
                                      VTDecompressionSessionRef *out) {
    assert(!allocator && f == &format && spec == &specification && decoder->making());
    assert(attrs == (scenario == BAD_SESSION ? NULL : &attributes));
    pthread_t other;
    assert(!pthread_create(&other, NULL, check_factory, NULL));
    assert(!pthread_join(other, NULL));
    if (scenario == BAD_SESSION) return -2;
    callback = *record;
    *out = CFRetain(&session);
    return 0;
}

OSStatus VTSessionCopyProperty(VTDecompressionSessionRef s, CFStringRef key, CFTypeRef allocator, CFTypeRef *out) {
    assert(!decoder->making() && s == &session && key == &using_hardware && !allocator);
    if (scenario == UNKNOWN_PROPERTY) return -3;
    *out = CFRetain(scenario == HARDWARE ? &yes : &no);
    return 0;
}

OSStatus CMBlockBufferCreateWithMemoryBlock(CFTypeRef allocator, void *bytes, size_t size, CFTypeRef storage,
                                           const CMBlockBufferCustomBlockSource *source, size_t offset,
                                           size_t length, uint32_t flags, CMBlockBufferRef *out) {
    assert(!allocator && !storage && !offset && !flags && size == length);
    assert(bytes == picture->data && size == picture->size && picture->refs == 2);
    assert(source->version == kCMBlockBufferCustomBlockSourceVersion && !source->AllocateBlock);
    assert(source->FreeBlock && source->refCon == picture);
    if (scenario == BAD_BLOCK) return -4;
    owner = *source;
    *out = CFRetain(&block);
    return 0;
}

OSStatus CMSampleBufferCreateReady(CFTypeRef allocator, CMBlockBufferRef b, CMVideoFormatDescriptionRef f,
                                   CMItemCount n, CMItemCount nt, const CMSampleTimingInfo *time,
                                   CMItemCount ns, const size_t *sizes, CMSampleBufferRef *out) {
    assert(!allocator && b == &block && f == &format && n == 1 && nt == 1 && ns == 1);
    assert(*sizes == picture->size);
    const CMSampleTimingInfo expected = {{0}, {(int64_t)picture->number, 1000, kCMTimeFlags_Valid, 0}, {0}};
    assert(!memcmp(&expected, time, sizeof expected));
    if (scenario == BAD_SAMPLE) return -5;
    *out = CFRetain(&sample);
    return 0;
}

static unsigned resets, waits, invalidations;
void CMSetAttachment(CFTypeRef s, CFStringRef key, CFTypeRef value, uint32_t mode) {
    assert(s == &sample && key == &reset && value == &yes && mode == kCMAttachmentMode_ShouldPropagate);
    resets++;
}

static void complete(void) {
    CMTime unknown = {0};
    OSStatus status = scenario == CALLBACK_THEN_REFUSED ? 7 : 0;
    callback.decompressionOutputCallback(callback.decompressionOutputRefCon, picture, status, 0,
                                         scenario == HIDDEN ? NULL : &image, unknown, unknown);
}

static void *deliver(void *unused) {
    (void)unused;
    complete();
    return NULL;
}

OSStatus VTDecompressionSessionDecodeFrame(VTDecompressionSessionRef s, CMSampleBufferRef data,
                                          uint32_t flags, void *source, VTDecodeInfoFlags *info) {
    assert(s == &session && data == &sample && source == picture && !info && picture->refs == 3);
    assert(flags == (kVTDecodeFrame_EnableAsynchronousDecompression |
                     (scenario == HIDDEN ? kVTDecodeFrame_DoNotOutputFrame : 0)));
    switch (scenario) {
    case REFUSED: return -6;
    case CALLBACK_THEN_REFUSED: complete(); return -6;
    case BACKGROUND:
        // Ensure the callback runs on another thread without assuming how
        // quickly the host schedules it relative to the 50 ms deadline.
        assert(!pthread_create(&worker, NULL, deliver, NULL));
        assert(!pthread_join(worker, NULL));
        break;
    case ON_WAIT: case NO_OUTPUT: pending = true; break;
    case HELD_BLOCK: CFRetain(&block); complete(); break;
    default: complete(); break;
    }
    return 0;
}

OSStatus VTDecompressionSessionWaitForAsynchronousFrames(VTDecompressionSessionRef s) {
    assert(s == &session);
    waits++;
    if (pending && (scenario == ON_WAIT || waits == 2)) {
        pending = false;
        complete();
    }
    return 0;
}

void VTDecompressionSessionInvalidate(VTDecompressionSessionRef s) {
    assert(s == &session && waits && !pending);
    invalidations++;
    if (scenario == HELD_BLOCK) CFRelease(&block);
}

struct result {
    uint64_t number;
    int32_t status;
    unsigned got_image, held_refs, waits, resets, invalidations;
};

static void exercise(const struct implementation *impl, struct result results[]) {
    decoder = impl;
    assert(decoder->resolve() && decoder->resolve() && !decoder->making());
    const uint8_t data[] = {2, 38, 1};
    picture = kept_new(data, sizeof data, 1);
    assert(picture && !decoder->open(picture, NULL));
    assert(kept_sets_add(&picture->sets, vps, sizeof vps));
    for (scenario = BAD_FORMAT; scenario <= HELD_BLOCK; scenario++) {
        waits = resets = invalidations = 0;
        struct mhs *s = decoder->open(picture, scenario == BAD_SESSION ? NULL : &attributes);
        assert(!decoder->making() && !specification.refs && !yes.refs && !no.refs);
        if (scenario <= HARDWARE) {
            assert(!s && !format.refs && !session.refs);
            assert(invalidations == (scenario == HARDWARE));
            continue;
        }
        assert(s);
        picture->number = UINT64_MAX - scenario;
        if (scenario == NORMAL) picture->image = (void *)CFRetain(&image);
        decoder->give(s, picture, scenario == HIDDEN, scenario == NORMAL);
        assert(picture->given && resets == (scenario == NORMAL));
        int32_t status = 0;
        void *out = decoder->take(s, picture, &status);
        if (scenario == REFUSED) complete(); // A late callback cannot override the error.
        if (scenario == BAD_BLOCK) assert(status == -4);
        else if (scenario == BAD_SAMPLE) assert(status == -5);
        else if (scenario == REFUSED) assert(status == -6 && picture->status == -6);
        else if (scenario == NO_OUTPUT) assert(status == kVTVideoDecoderMalfunctionErr);
        else if (scenario == CALLBACK_THEN_REFUSED) assert(status == 7);
        else assert(!status);
        assert(out == (status >= 0 && scenario != HIDDEN ? &image : NULL));
        assert(!picture->image && image.refs == (out != NULL));
        if (out) {
            int32_t repeated = -1;
            assert(!decoder->take(s, picture, &repeated) && repeated == status);
            CFRelease(out);
        }
        unsigned held = picture->refs;
        assert(held == (status < 0 || scenario == HELD_BLOCK ? 2 : 1));
        decoder->close(s);
        assert(!format.refs && !session.refs && !sample.refs && !block.refs && picture->refs == 1);
        assert(invalidations == 1 && waits == (scenario == ON_WAIT || scenario == NO_OUTPUT ? 2 : 1));
        results[scenario] = (struct result){picture->given, status, out != NULL, held, waits, resets, invalidations};
        if (scenario == NO_OUTPUT) {
            assert(picture->image == &image && image.refs == 1);
            CFRelease(picture->image);
            picture->image = NULL;
        }
    }
    kept_release(picture);
    assert(!image.refs);
}

int main(void) {
    static const pthread_mutex_t initial = PTHREAD_MUTEX_INITIALIZER;
    const uint64_t storage[8] = {
#ifdef __APPLE__
        0x32aaaba7
#else
        0
#endif
    };
    assert(!memcmp(&initial, storage, sizeof initial));
    const struct implementation reference = {
        reference_mhs_resolve, reference_mhs_making, reference_mhs_open,
        reference_mhs_give, reference_mhs_take, reference_mhs_close
    };
    const struct implementation rust = {mhs_resolve, mhs_making, mhs_open, mhs_give, mhs_take, mhs_close};
    struct result expected[HELD_BLOCK + 1] = {0}, actual[HELD_BLOCK + 1] = {0};
    exercise(&reference, expected);
    exercise(&rust, actual);
    assert(!memcmp(expected, actual, sizeof expected));
    puts("Software decoder matched C for session setup, callback timing, errors and reference ownership.");
    return 0;
}
