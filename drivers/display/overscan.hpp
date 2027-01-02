#pragma once
#include <stdint.h>

namespace pectin::display::overscan {

// CTA-861 video capability values. IOAVVideoScanInformation uses the same ones.
enum class Scan : uint8_t { none, overscan, underscan, selectable };

// What a monitor does with the edges of a picture. macOS offers its Underscan
// slider while the current timing is marked as overscanned. This follows
// IOAVFamily in 26B131, so the slider appears for the same monitors as on a Mac.
struct Sink {
    Scan preferred, computer, television;
};

static_assert(sizeof(Sink) == 3 && alignof(Sink) == 1);

} // namespace pectin::display::overscan
