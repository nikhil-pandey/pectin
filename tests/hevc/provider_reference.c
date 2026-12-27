// Exercise the original constructor and class callbacks alongside the port.
#define mhp_install reference_install
#define mhp_note reference_note
#include <os/log.h>
#include "../../media/hevc/src/provider.c"
#include "../../media/hevc/plugin/hook.c"

void reference_start(void) {
    hevcStart();
}
