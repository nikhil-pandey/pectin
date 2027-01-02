// SPDX-License-Identifier: MIT
#pragma once

static_assert(sizeof(int) == 4 && sizeof(unsigned) == 4);

extern "C" {
// Called when registration of the onboard Bluetooth controller starts.
void pectin_runtime_enable_bluetooth() noexcept;

int pectin_runtime_vmm_present(void *oid, void *request,
                               void (*self_name)(char *, int),
                               bool (*get_default)(const char *, void *, unsigned),
                               int (*handle_int)(void *, void *, int, void *)) noexcept;
}
