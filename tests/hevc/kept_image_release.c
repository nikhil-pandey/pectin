#include <CoreFoundation/CoreFoundation.h>

// The parity test assigns an independent counter to each implementation's image.
void CFRelease(const void *image) {
    ++*(unsigned *)image;
}
