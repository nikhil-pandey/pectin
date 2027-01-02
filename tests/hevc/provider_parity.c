// Both implementations register with this same fake VideoToolbox. Invoke
// only their published callbacks and compare the session and worker events.
#include "../../media/hevc/src/engine.h"
#include "../../media/hevc/src/software.h"
#include "../../crates/hevc-videotoolbox/native/provider_spi.c"
#include <mach-o/dyld.h>
#include <assert.h>
#include <stdio.h>
#include <string.h>

_Static_assert(sizeof(struct mhe_client) == 64 && _Alignof(struct mhe_client) == 8, "callback table");
_Static_assert(sizeof(struct mhe_info) == 16 && offsetof(struct mhe_info, full_range) == 12, "format");
_Static_assert(sizeof(enum mhe_status) == 4 && MHE_OK == 0 && MHE_SKIPPED == 1 && MHE_LEADING == 2 &&
    MHE_DAMAGED == 3 && MHE_NO_REFERENCE == 4 && MHE_UNSUPPORTED == 5 && MHE_DEAD == 6 && MHE_TAKEN_OVER == 7,
    "decode status");
#define OFFSET(field, offset) _Static_assert(offsetof(struct mhe_client, field) == offset, #field)
OFFSET(context, 0);
OFFSET(take, 8);
OFFSET(emit, 16);
OFFSET(software_open, 24);
OFFSET(software_give, 32);
OFFSET(software_take, 40);
OFFSET(software_close, 48);
OFFSET(note, 56);

#undef OFFSET

extern void reference_start(void);
typedef OSStatus (*Factory)(FourCharCode, CFAllocatorRef, VTVideoDecoderRef *);
static Factory factories[5];
static const CMBaseClass *base_class;
static const VTVideoDecoderClass *decoder;
static uint64_t storage[5];
static int session, pool, token, engine, software;
static bool available, making, resolved, in_software;
static bool fail_number;
static unsigned fail_dictionary;
static struct mhe_client client;

struct report {
    unsigned registered, notes, created, destroyed, finished, offers, copies, parameters;
    unsigned submissions, emissions, removed, locks, unlocks, gives, closes;
    int64_t shown;
    unsigned flags;
    int status;
    unsigned info;
    uint32_t format, width, height;
    uint8_t planes[2][96];
};
static struct report report;

static const char *program = "WindowServer";
static image_callback added;

const char *test_getprogname(void) { return program; }
int test_dladdr(const void *header, Dl_info *image) {
    if (!header) return 0;
    image->dli_fname = ((const struct mach_header *)header)->name;
    return 1;
}
void _dyld_register_func_for_add_image(image_callback callback) {
    assert(!added);
    added = callback;
}
os_log_t os_log_create(const char *subsystem, const char *category) {
    assert(!strcmp(subsystem, "io.github.cosmo.pectin.hevc") && !strcmp(category, "decoder"));
    return &report;
}
void os_log(os_log_t log, const char *format, const char *app, const char *what, int value) {
    assert(log == &report && !strcmp(format, "%{public}s %{public}s %d") && app == program);
    assert(what && (!strncmp(what, "registered", 10) || !strncmp(what, "start", 5) ||
                    !strcmp(what, "factory refused")));
    if (!strncmp(what, "registered", 10)) assert(value == 0);
    report.notes++;
}

// CFDictionaryCreate takes a snapshot of each number or string before the
// provider releases its temporary objects. Track every retained reference.
struct object {
    int refs, number;
    uint32_t format, width, height;
    const char *name;
    bool hardware;
} yes, no, atoms, data, array, original, changed, attributes, source, output, temporaries[12];

const CFTypeRef kCFBooleanTrue = &yes, kCFBooleanFalse = &no;
const unsigned char kCFTypeDictionaryKeyCallBacks = 1, kCFTypeDictionaryValueCallBacks = 2;
const CFStringRef kCVPixelBufferPixelFormatTypeKey = "format", kCVPixelBufferWidthKey = "width";
const CFStringRef kCVPixelBufferHeightKey = "height", kCVPixelBufferIOSurfacePropertiesKey = "surface";
const CFStringRef kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms = "atoms";
const CFStringRef kCMFormatDescriptionExtension_ContainsAlphaChannel = "alpha";
const CFStringRef kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder = "hardware";
const CFStringRef kCMSampleBufferAttachmentKey_ResetDecoderBeforeDecoding = "reset";

CFTypeRef CFRetain(CFTypeRef value) {
    assert(value);
    ((struct object *)value)->refs++;
    return value;
}
void CFRelease(CFTypeRef value) {
    struct object *object = (void *)value;
    assert(object && object->refs > 0);
    object->refs--;
}
static struct object *temporary(void) {
    for (unsigned i = 0; i < sizeof temporaries / sizeof temporaries[0]; ++i) {
        if (!temporaries[i].refs) {
            temporaries[i] = (struct object){.refs = 1};
            return &temporaries[i];
        }
    }
    abort();
}
CFNumberRef CFNumberCreate(CFAllocatorRef allocator, ptrdiff_t type, const int *value) {
    assert(!allocator && type == kCFNumberIntType);
    if (fail_number) return NULL;
    struct object *object = temporary();
    object->number = *value;
    return object;
}
CFDictionaryRef CFDictionaryCreate(CFTypeRef allocator, const void **keys, const void **values,
                                  ptrdiff_t count, const void *kc, const void *vc) {
    assert(!allocator && kc == &kCFTypeDictionaryKeyCallBacks && vc == &kCFTypeDictionaryValueCallBacks);
    if (fail_dictionary && !--fail_dictionary) return NULL;
    struct object *dict = temporary();
    for (ptrdiff_t i = 0; i < count; i++) {
        const struct object *v = values[i];
        const char *key = keys[i];
        if (!strcmp(key, "CMClassImplementationID")) dict->name = values[i];
        else if (!strcmp(key, "VTIsHardwareAccelerated")) dict->hardware = v == &yes;
        else if (!strcmp(key, "VTRating")) dict->number = v->number;
        else if (!strcmp(key, "format")) dict->format = v->number;
        else if (!strcmp(key, "width")) dict->width = v->number;
        else if (!strcmp(key, "height")) dict->height = v->number;
        else assert((!strcmp(key, "surface") || !strcmp(key, "hardware")) && v->refs);
    }
    return dict;
}
Boolean CFEqual(CFTypeRef a, CFTypeRef b) { return !strcmp(a, b); }
size_t CFGetTypeID(CFTypeRef v) { return v == &atoms ? 1 : v == &array ? 2 : v == &data ? 3 : 4; }
size_t CFDictionaryGetTypeID(void) { return 1; }
size_t CFArrayGetTypeID(void) { return 2; }
size_t CFDataGetTypeID(void) { return 3; }
static bool multiview, alpha;
static int entries;
static uint8_t config = 1;
Boolean CFDictionaryContainsKey(CFDictionaryRef d, CFStringRef key) {
    assert(d == &atoms && !strcmp(key, "lhvC"));
    return multiview;
}
CFTypeRef CFDictionaryGetValue(CFDictionaryRef d, CFStringRef key) {
    assert(d == &atoms && !strcmp(key, "hvcC"));
    return entries ? &array : &data;
}
ptrdiff_t CFArrayGetCount(CFTypeRef v) { assert(v == &array); return entries; }
CFTypeRef CFArrayGetValueAtIndex(CFTypeRef v, ptrdiff_t i) { assert(v == &array && !i); return &data; }
const uint8_t *CFDataGetBytePtr(CFDataRef d) { assert(d == &data && data.refs); return &config; }
ptrdiff_t CFDataGetLength(CFDataRef d) { assert(d == &data); return 1; }

static FourCharCode subtype = 'hvc1';
CFTypeRef CMFormatDescriptionGetExtension(CMFormatDescriptionRef f, CFStringRef key) {
    assert(f == &original || f == &changed);
    if (key == kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms) return &atoms;
    assert(key == kCMFormatDescriptionExtension_ContainsAlphaChannel);
    return alpha ? &yes : &no;
}
FourCharCode CMFormatDescriptionGetMediaSubType(CMFormatDescriptionRef f) {
    assert(f == &original || f == &changed);
    return subtype;
}
Boolean CMFormatDescriptionEqual(CMFormatDescriptionRef a, CMFormatDescriptionRef b) { return a == b; }

OSStatus VTRegisterVideoDecoderWithInfo(FourCharCode type, CFDictionaryRef info, void *factory) {
    // The service becomes available only on the second notification.
    const unsigned order[] = {3, 4, 0, 1, 2};
    const unsigned types[] = {'hvc1', 'hev1', 'dvhe', 'hev1', 'dvhe'};
    assert(report.registered < 5);
    unsigned i = order[report.registered++];
    const struct object *d = info;
    assert(type == types[i] && !strcmp(d->name, mhp_names[i]));
    assert(d->hardware == (i < 3) && d->number == (i < 3 ? 1000 : 100));
    factories[i] = (Factory)factory;
    return 0;
}
CMBaseClassID VTVideoDecoderGetClassID(void) { return &engine; }
OSStatus CMDerivedObjectCreate(CFAllocatorRef a, const CMBaseVTable *table, CMBaseClassID id, CMBaseObjectRef *out) {
    assert(!a && id == &engine && !table->reserved);
    base_class = table->baseClass;
    decoder = ((const VTVideoDecoderVTable *)table)->videoDecoderClass;
    assert(base_class->version == 1 && decoder->version == 2 && base_class->derivedStorageSize == sizeof storage);
    memset(storage, 0xff, sizeof storage);
    *out = storage;
    return 0;
}
void *CMBaseObjectGetDerivedStorage(CMBaseObjectRef object) { assert(object == storage); return storage; }

static bool segmented, copy_fails, reset;
static unsigned count = 1;
static size_t size = 4;
static char bytes[] = "HEVC";
static CMTime presentation;
static CMFormatDescriptionRef new_format;
CMBlockBufferRef CMSampleBufferGetDataBuffer(CMSampleBufferRef s) { assert(s == bytes); return bytes; }
CMFormatDescriptionRef CMSampleBufferGetFormatDescription(CMSampleBufferRef s) { assert(s == bytes); return new_format; }
ptrdiff_t CMSampleBufferGetNumSamples(CMSampleBufferRef s) { assert(s == bytes); return count; }
CMTime CMSampleBufferGetPresentationTimeStamp(CMSampleBufferRef s) { assert(s == bytes); return presentation; }
CFTypeRef CMGetAttachment(CFTypeRef s, CFStringRef key, uint32_t *mode) {
    assert(s == bytes && key == kCMSampleBufferAttachmentKey_ResetDecoderBeforeDecoding && !mode);
    return reset ? &yes : NULL;
}
size_t CMBlockBufferGetDataLength(CMBlockBufferRef b) { assert(b == bytes); return size; }
OSStatus CMBlockBufferGetDataPointer(CMBlockBufferRef b, size_t offset, size_t *part, size_t *total, char **out) {
    assert(b == bytes && !offset && !total);
    *part = segmented ? 2 : size;
    *out = bytes;
    return 0;
}
OSStatus CMBlockBufferCopyDataBytes(CMBlockBufferRef b, size_t offset, size_t length, void *dest) {
    assert(b == bytes && !offset && length == 4);
    report.copies++;
    memcpy(dest, bytes, length);
    return copy_fails ? -1 : 0;
}

static int offer_error;
static bool wrong_pool;
static uint8_t whole[2][96];
OSStatus VTDecoderSessionSetPixelBufferAttributes(VTVideoDecoderSession s, CFDictionaryRef d) {
    assert(s == &session);
    const struct object *v = d;
    report.offers++;
    report.format = v->format;
    report.width = v->width;
    report.height = v->height;
    return offer_error;
}
CVPixelBufferPoolRef VTDecoderSessionGetPixelBufferPool(VTVideoDecoderSession s) { assert(s == &session); return &pool; }
CFDictionaryRef CVPixelBufferPoolGetPixelBufferAttributes(CVPixelBufferPoolRef p) { assert(p == &pool); return &attributes; }
OSStatus CVPixelBufferPoolCreatePixelBuffer(CFAllocatorRef a, CVPixelBufferPoolRef p, CVPixelBufferRef *out) {
    assert(!a && p == &pool && !output.refs);
    output.format = report.format;
    output.width = report.width + wrong_pool;
    output.height = report.height;
    *out = (void *)CFRetain(&output);
    return 0;
}
OSStatus CVPixelBufferLockBaseAddress(CVPixelBufferRef b, uint64_t flags) {
    assert((b == &source && flags == 1) || (b == &output && !flags));
    report.locks++;
    return 0;
}
OSStatus CVPixelBufferUnlockBaseAddress(CVPixelBufferRef b, uint64_t flags) {
    assert((b == &source && flags == 1) || (b == &output && !flags));
    report.unlocks++;
    return 0;
}
void *CVPixelBufferGetBaseAddressOfPlane(CVPixelBufferRef b, size_t plane) {
    assert(plane < 2 && report.locks > report.unlocks);
    return b == &source ? whole[plane] : report.planes[plane];
}
size_t CVPixelBufferGetBytesPerRowOfPlane(CVPixelBufferRef b, size_t plane) {
    assert(plane < 2 && (b == &source || b == &output));
    return 16;
}
OSType CVPixelBufferGetPixelFormatType(CVPixelBufferRef b) { return ((struct object *)b)->format; }
size_t CVPixelBufferGetWidth(CVPixelBufferRef b) { return ((struct object *)b)->width; }
size_t CVPixelBufferGetHeight(CVPixelBufferRef b) { return ((struct object *)b)->height; }
void CVBufferRemoveAllAttachments(CVPixelBufferRef b) { assert(b == &source); report.removed++; }
OSStatus VTDecoderSessionEmitDecodedFrame(VTVideoDecoderSession s, VTVideoDecoderFrame frame, OSStatus status,
                                          VTDecodeInfoFlags flags, CVImageBufferRef b) {
    assert(s == &session && frame == &token && (!b || ((struct object *)b)->refs == 1));
    report.emissions++;
    report.info = flags;
    report.status = status;
    return 0;
}

static enum mhe_status parameter_result;
static int software_result;
bool mhe_available(void) { return available; }
bool mhs_resolve(void) { return resolved; }
bool mhs_making(void) { return making; }
enum mhe_status mhe_probe(const uint8_t *h, size_t n, struct mhe_info *info) {
    assert(h == &config && n == 1 && data.refs);
    if (!config) return MHE_UNSUPPORTED;
    *info = (struct mhe_info){4, 4, 8, 0};
    return MHE_OK;
}
enum mhe_status mhe_create(const uint8_t *h, size_t n, const struct mhe_client *c, struct mhe **out) {
    assert(h == &config && n == 1 && data.refs);
    report.created++;
    client = *c;
    in_software = false;
    *out = (void *)&engine;
    return MHE_OK;
}
enum mhe_status mhe_create_software(const uint8_t *h, size_t n, const struct mhe_client *c, struct mhe **out) {
    enum mhe_status status = mhe_create(h, n, c, out);
    in_software = true;
    return status;
}
enum mhe_status mhe_parameters(struct mhe *e, const uint8_t *h, size_t n) {
    assert((void *)e == &engine && h == &config && n == 1 && data.refs);
    report.parameters++;
    return parameter_result;
}
enum mhe_status mhe_decode(struct mhe *e, const uint8_t *p, size_t n, void *frame, int64_t shown, unsigned flags) {
    assert((void *)e == &engine && frame == &token && n == 4 && !memcmp(p, bytes, n));
    assert(((const void *)p != bytes) == segmented);
    report.submissions++;
    report.shown = shown;
    report.flags = flags;
    return MHE_OK;
}
bool mhe_in_software(struct mhe *e) { assert((void *)e == &engine); return in_software; }
void mhe_finish(struct mhe *e) { assert((void *)e == &engine); report.finished++; }
void mhe_destroy(struct mhe *e) { assert((void *)e == &engine); report.destroyed++; }
bool sand_convert(const struct sand_picture *s, const struct sand_planes *out, uint32_t from, uint32_t to) {
    assert(!from && to == s->height);
    for (int i = 0; i < 2; ++i) {
        assert(out->plane[i] == report.planes[i] && out->stride[i] == 16);
    }
    return true;
}
struct mhs *mhs_open(const struct kept *k, CFDictionaryRef d) {
    if (k->depth && !k->left && !k->top) assert(d == &attributes);
    else {
        const struct object *v = d;
        assert(!v->width && !v->height && v->format == (k->depth ? 'xf20' : 0));
    }
    return (void *)&software;
}
void mhs_give(struct mhs *s, struct kept *k, bool hidden, bool first) {
    assert((void *)s == &software && k && hidden && first);
    report.gives++;
}
void *mhs_take(struct mhs *s, struct kept *k, int32_t *status) {
    assert((void *)s == &software && k && !source.refs);
    *status = software_result;
    return software_result ? NULL : (void *)CFRetain(&source);
}
void mhs_close(struct mhs *s) { assert((void *)s == &software); report.closes++; }

static void exercise_worker(void) {
    struct sand_picture picture = {.depth = 8, .width = 4, .height = 4};
    wrong_pool = true;
    assert(!client.take(client.context, &token, &picture, 0) && !output.refs);
    wrong_pool = false;
    void *image = client.take(client.context, &token, &picture, 0);
    assert(image == &output && report.offers == 2);
    client.emit(client.context, &token, MHE_OK, image, false);
    assert(!output.refs && !report.status && !report.info);
    const int codes[] = {0, 0, -17694, -12909, -17694, -12910, -12911, -12909};
    const unsigned flags[] = {1, 3, 11, 1, 11, 1, 1, 1};
    for (unsigned i = 0; i < 8; ++i) {
        client.emit(client.context, &token, i, NULL, true);
        assert(report.status == codes[i] && report.info == flags[i]);
    }

    struct kept k = {.width = 4, .height = 4};
    void *s = client.software_open(client.context, &k);
    client.software_close(s);
    k.depth = 8;
    s = client.software_open(client.context, &k);
    client.software_give(s, &k, true, true);
    enum mhe_status status = MHE_OK;
    const int errors[] = {-17694, -12911, -12903, -1};
    const enum mhe_status expected[] = {MHE_NO_REFERENCE, MHE_DEAD, MHE_DEAD, MHE_DAMAGED};
    for (unsigned i = 0; i < 4; ++i) {
        software_result = errors[i];
        assert(!client.software_take(client.context, s, &k, &status) && status == expected[i]);
    }
    software_result = 0;
    source = (struct object){.format = '420f', .width = 4, .height = 4};
    image = client.software_take(client.context, s, &k, &status);
    assert(status == MHE_OK && image == &source && report.removed == 1 && report.format == '420f');
    client.emit(client.context, &token, status, image, true);
    client.software_close(s);

    k.left = k.top = 2;
    k.depth = 10;
    k.full_range = 1;
    s = client.software_open(client.context, &k);
    assert(!client.software_take(client.context, s, &k, &status) && status == MHE_DAMAGED && !source.refs);
    source = (struct object){.format = 'xf20', .width = 6, .height = 6};
    for (unsigned i = 0; i < sizeof whole; ++i) ((uint8_t *)whole)[i] = i;
    image = client.software_take(client.context, s, &k, &status);
    assert(status == MHE_OK && image == &output && !source.refs && report.format == 'xf20');
    for (int plane = 0; plane < 2; plane++) {
        for (int row = 0; row < (4 >> plane); row++) {
            assert(!memcmp(report.planes[plane] + row * 16, whole[plane] + (row + (2 >> plane)) * 16 + 4, 8));
            assert(!report.planes[plane][row * 16 + 8]);
        }
    }
    client.emit(client.context, &token, status, image, false);
    client.software_close(s);
    assert(report.locks == 3 && report.unlocks == 3 && !output.refs);
}

static void exercise_session(void *object) {
    OSStatus (*decode)(VTVideoDecoderRef, VTVideoDecoderFrame, CMSampleBufferRef, VTDecodeFrameFlags, VTDecodeInfoFlags *) =
        decoder->decodeFrame;
    Boolean (*accepts)(void *, CFTypeRef) = (void *)decoder->canAcceptFormatDescription;
    OSStatus (*finish)(void *) = (void *)decoder->finishDelayedFrames;
    OSStatus (*supported)(void *, CFDictionaryRef *) = (void *)decoder->copySupportedPropertyDictionary;
    assert(decode(object, &token, bytes, 0, NULL) == kVTInvalidSessionErr);
    assert(decoder->startSession(object, NULL, &original) == kVTParameterErr);
    subtype = 'dvhe';
    assert(decoder->startSession(object, &session, &original) == kVTVideoDecoderUnsupportedDataFormatErr);
    subtype = 'hvc1';
    multiview = true;
    assert(decoder->startSession(object, &session, &original) == kVTVideoDecoderUnsupportedDataFormatErr);
    multiview = false;
    alpha = true;
    assert(decoder->startSession(object, &session, &original) == kVTVideoDecoderUnsupportedDataFormatErr);
    alpha = false;
    entries = 2;
    assert(decoder->startSession(object, &session, &original) == kVTVideoDecoderUnsupportedDataFormatErr);
    entries = 1;
    offer_error = -17;
    assert(decoder->startSession(object, &session, &original) == -17 && report.destroyed == 1);
    offer_error = 0;
    assert(!decoder->startSession(object, &session, &original) && report.format == '420v');
    assert(decoder->startSession(object, &session, &original) == kVTParameterErr);
    assert(original.refs == 1 && !data.refs && accepts(object, &changed));
    config = 0;
    assert(!accepts(object, &changed));
    config = 1;
    CFTypeRef property = NULL;
    assert(!supported(object, &property));
    CFRelease(property);
    assert(base_class->copyProperty(object, "other", NULL, &property) == kVTPropertyNotSupportedErr);
    assert(!base_class->copyProperty(object, "hardware", NULL, &property) && property == &yes);
    CFRelease(property);

    count = 2;
    assert(decode(object, &token, bytes, 0, NULL) == kVTVideoDecoderBadDataErr);
    count = 1;
    size = (64u << 20) + 1;
    assert(decode(object, &token, bytes, 0, NULL) == kVTVideoDecoderBadDataErr);
    size = 4;
    segmented = copy_fails = true;
    assert(decode(object, &token, bytes, 0, NULL) == kVTVideoDecoderBadDataErr);
    copy_fails = false;
    new_format = &changed;
    parameter_result = MHE_NO_REFERENCE;
    assert(decode(object, &token, bytes, 0, NULL) == kVTVideoDecoderReferenceMissingErr);
    assert(original.refs && !changed.refs && !data.refs);
    parameter_result = MHE_OK;
    reset = true;
    presentation = (CMTime){-5, 3, 3, 0};
    VTDecodeInfoFlags info = 0x80;
    assert(!decode(object, &token, bytes, 7, &info));
    assert(info == 0x81 && report.shown == -1666666 && report.flags == 15);
    assert(!original.refs && changed.refs == 1 && !data.refs);
    reset = segmented = false;
    presentation.flags = 5;
    assert(!decode(object, &token, bytes, 0, NULL));
    assert(report.shown == MHE_NO_TIME && !report.flags && report.copies == 2 && report.parameters == 2);
    new_format = NULL;
    exercise_worker();
    assert(!finish(object) && report.finished == 1);
    assert(!base_class->invalidate(object));
    base_class->finalize(object);
    assert(!changed.refs && report.destroyed == 2);

    assert(!factories[3]('hev1', NULL, &object));
    config = 0;
    entries = 0;
    subtype = 'hev1';
    assert(!decoder->startSession(object, &session, &original));
    assert(!base_class->copyProperty(object, "hardware", NULL, &property) && property == &no);
    CFRelease(property);
    base_class->finalize(object);
    config = 1;
    assert(!original.refs && report.destroyed == 3);
}

static struct report run(void (*start)(void)) {
    memset(&report, 0, sizeof report);
    memset(factories, 0, sizeof factories);
    available = resolved = false;
    added = NULL;
    program = "WindowServer";
    start();
    assert(!added);
    program = "QuickTime Player";
    start();
    assert(added);
    added(NULL, 0);
    added(&(struct mach_header){NULL}, 0);
    added(&(struct mach_header){"/VideoToolbox.framework/Versions/A/VideoToolbox.x"}, 0);
    struct mach_header video = {"/System/Library/Frameworks/VideoToolbox.framework/Versions/A/VideoToolbox"};
    added(&video, 0);
    assert(!report.registered);
    resolved = true;
    added(&video, 0);
    assert(report.registered == 2 && factories[3] && factories[4]);
    available = true;
    added(&video, 0);
    added(&video, 0);
    assert(report.registered == 5 && factories[0] && factories[1] && factories[2]);
    void *object = storage;
    assert(factories[0]('hvc1', NULL, NULL) == kVTParameterErr);
    assert(factories[3]('hvc1', NULL, &object) == kVTVideoDecoderUnsupportedDataFormatErr && !object);
    making = true;
    assert(factories[1]('hev1', NULL, &object) == kVTVideoDecoderUnsupportedDataFormatErr);
    assert(factories[4]('dvhe', NULL, &object) == kVTVideoDecoderUnsupportedDataFormatErr);
    making = available = false;
    assert(factories[0]('hvc1', NULL, &object) == kVTVideoDecoderUnsupportedDataFormatErr);
    available = true;
    assert(!factories[0]('hvc1', NULL, &object) && object == storage);
    exercise_session(object);
    assert(!yes.refs && !no.refs && !data.refs && !source.refs && !output.refs);
    for (unsigned i = 0; i < sizeof temporaries / sizeof temporaries[0]; ++i) assert(!temporaries[i].refs);
    return report;
}

// Only the Rust boundary handles null Create results. The C implementation
// would pass them to CoreFoundation, so keep this outside the comparison.
static void allocation_failures(void) {
    void *object = NULL;
    assert(!factories[0]('hvc1', NULL, &object));
    OSStatus (*supported)(void *, CFDictionaryRef *) = (void *)decoder->copySupportedPropertyDictionary;
    for (unsigned failure = 1; failure <= 2; ++failure) {
        fail_dictionary = failure;
        CFDictionaryRef result = NULL;
        assert(supported(object, &result) == kVTAllocationFailedErr && !result);
    }
    fail_number = true;
    assert(decoder->startSession(object, &session, &original) == kVTAllocationFailedErr);
    fail_number = false;
    assert(report.created == report.destroyed && !original.refs && !data.refs);
    for (unsigned i = 0; i < sizeof temporaries / sizeof temporaries[0]; ++i) assert(!temporaries[i].refs);
}

int main(void) {
    assert(!added); // Both constructors saw WindowServer before main.
    struct report native = run(reference_start);
    struct report rust = run(install);
    assert(!memcmp(&native, &rust, sizeof native));
    allocation_failures();
    printf("Matched %u registrations, %u engines, %u submissions, %u emissions and cropped planes.\n",
           rust.registered, rust.created, rust.submissions, rust.emissions);
    return 0;
}
