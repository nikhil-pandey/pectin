// Native framework symbols for the Rust software decoder's real dlsym calls.
// Only this fixture owns the framework objects and invokes the SDK callbacks.
#include "../../media/hevc/src/kept.h"
#include <VideoToolbox/VideoToolbox.h>
#include <assert.h>
#include <pthread.h>
#include <string.h>

struct responses {
    int32_t format, session, property, block, sample, decode, callback;
    uint32_t deliver_on_wait;
    bool hardware, hidden, background, hold_block;
};
static struct responses reply;
static bool (*making)(void);
static struct kept *picture;
static VTDecompressionOutputCallbackRecord callback;
static CMBlockBufferCustomBlockSource owner;
static bool pending;

struct object { atomic_uint refs; };
static struct object specification, format, session, block, sample;
struct object software_image, software_attributes;
static struct object yes, no, enable, using_hardware, reset;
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
    assert(!making() && !allocator && !extensions && length == 1);
    assert(n == 1 && sizes[0] == sizeof vps && !memcmp(sets[0], vps, sizeof vps));
    if (reply.format) return reply.format;
    *out = CFRetain(&format);
    return 0;
}

static void *check_factory(void *unused) {
    (void)unused;
    assert(!making());
    return NULL;
}

OSStatus VTDecompressionSessionCreate(CFTypeRef allocator, CMVideoFormatDescriptionRef f, CFDictionaryRef spec,
                                      CFDictionaryRef attrs, const VTDecompressionOutputCallbackRecord *record,
                                      VTDecompressionSessionRef *out) {
    assert(!allocator && f == &format && spec == &specification && making());
    assert(attrs == (reply.session ? NULL : &software_attributes));
    pthread_t other;
    assert(!pthread_create(&other, NULL, check_factory, NULL));
    assert(!pthread_join(other, NULL));
    if (reply.session) return reply.session;
    callback = *record;
    *out = CFRetain(&session);
    return 0;
}

OSStatus VTSessionCopyProperty(VTDecompressionSessionRef s, CFStringRef key, CFTypeRef allocator, CFTypeRef *out) {
    assert(!making() && s == &session && key == &using_hardware && !allocator);
    if (reply.property) return reply.property;
    *out = CFRetain(reply.hardware ? &yes : &no);
    return 0;
}

OSStatus CMBlockBufferCreateWithMemoryBlock(CFTypeRef allocator, void *bytes, size_t size, CFTypeRef storage,
                                           const CMBlockBufferCustomBlockSource *source, size_t offset,
                                           size_t length, uint32_t flags, CMBlockBufferRef *out) {
    assert(!allocator && !storage && !offset && !flags && size == length);
    assert(bytes == picture->data && size == picture->size && picture->refs == 2);
    assert(source->version == kCMBlockBufferCustomBlockSourceVersion && !source->AllocateBlock);
    assert(source->FreeBlock && source->refCon == picture);
    if (reply.block) return reply.block;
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
    if (reply.sample) return reply.sample;
    *out = CFRetain(&sample);
    return 0;
}

static unsigned resets, waits, invalidations;
void CMSetAttachment(CFTypeRef s, CFStringRef key, CFTypeRef value, uint32_t mode) {
    assert(s == &sample && key == &reset && value == &yes && mode == kCMAttachmentMode_ShouldPropagate);
    resets++;
}

void software_complete(void) {
    CMTime unknown = {0};
    callback.decompressionOutputCallback(callback.decompressionOutputRefCon, picture, reply.callback, 0,
                                         reply.hidden ? NULL : &software_image, unknown, unknown);
}

static void *deliver(void *unused) {
    (void)unused;
    software_complete();
    return NULL;
}

OSStatus VTDecompressionSessionDecodeFrame(VTDecompressionSessionRef s, CMSampleBufferRef data,
                                          uint32_t flags, void *source, VTDecodeInfoFlags *info) {
    assert(s == &session && data == &sample && source == picture && !info && picture->refs == 3);
    assert(flags == (kVTDecodeFrame_EnableAsynchronousDecompression |
                     (reply.hidden ? kVTDecodeFrame_DoNotOutputFrame : 0)));
    if (reply.background) {
        pthread_t worker;
        assert(!pthread_create(&worker, NULL, deliver, NULL));
        assert(!pthread_join(worker, NULL));
    } else if (reply.deliver_on_wait) {
        pending = true;
    } else if (!reply.decode || reply.callback) {
        if (reply.hold_block) CFRetain(&block);
        software_complete();
    }
    return reply.decode;
}

OSStatus VTDecompressionSessionWaitForAsynchronousFrames(VTDecompressionSessionRef s) {
    assert(s == &session);
    waits++;
    if (pending && waits == reply.deliver_on_wait) {
        pending = false;
        software_complete();
    }
    return 0;
}

void VTDecompressionSessionInvalidate(VTDecompressionSessionRef s) {
    assert(s == &session && waits && !pending);
    invalidations++;
    if (reply.hold_block) CFRelease(&block);
}

void software_script(struct kept *k, bool (*check)(void), const struct responses *responses) {
    static const pthread_mutex_t initial = PTHREAD_MUTEX_INITIALIZER;
    const uint64_t storage[8] = {
#ifdef __APPLE__
        0x32aaaba7
#else
        0
#endif
    };
    assert(!memcmp(&initial, storage, sizeof initial));
    picture = k;
    making = check;
    reply = *responses;
    waits = resets = invalidations = 0;
}

struct observations {
    uint32_t waits, resets, invalidations;
    uint32_t specification, yes, no, format, session, sample, block, image;
};
struct observations software_observe(void) {
    return (struct observations){
        waits, resets, invalidations, specification.refs, yes.refs, no.refs,
        format.refs, session.refs, sample.refs, block.refs, software_image.refs,
    };
}
