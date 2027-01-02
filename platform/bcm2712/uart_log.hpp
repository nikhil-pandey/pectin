#pragma once
// Direct diagnostics for timeouts and faults when IOLog cannot make
// progress. Stage 1 supplies the one selected PL011 in the Apple tree.
#include "vma2_kpi.hpp"

namespace pectin::uartlog {
struct Console;
extern "C" const Console pectin_uart_console;
extern "C" bool pectin_uart_ready() noexcept;
extern "C" void pectin_uart_log(const char *format, const uint64_t *words, size_t count) noexcept;

template <typename... Args>
inline void log(const char *fmt, Args... args) noexcept {
    if constexpr (sizeof...(Args) == 0) {
        pectin_uart_log(fmt, nullptr, 0u);
    } else {
        const uint64_t packed[sizeof...(Args)] = {to_darwin_vararg(args)...};
        pectin_uart_log(fmt, packed, sizeof...(Args));
    }
}

}  // namespace pectin::uartlog

/* klog + direct UART copy, for V3D lines that must survive (faults, timeouts, resets). */
#define vlog(...)                              \
    do {                                       \
        ::pectin::klog(__VA_ARGS__);            \
        ::pectin::uartlog::log(__VA_ARGS__);    \
    } while (0)
