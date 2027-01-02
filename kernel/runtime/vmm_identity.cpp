#include "vma2_kpi.hpp"
#include "../../crates/kernel-runtime/native/vmm_identity.hpp"

/* Replaces sysctl_hv_vmm_present (kern.hv_vmm_present). kernel/interfaces/build.py
 * branches here from the first instruction of Apple's handler. */
extern "C" int pectin_hv_vmm_present_hook(void *oidp, void *, int, void *req) {
    return pectin_runtime_vmm_present(oidp, req, kpi_proc_selfname, kpi_PE_get_default, kpi_sysctl_handle_int);
}
