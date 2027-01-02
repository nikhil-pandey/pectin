//! Expansion header IRQ routing from drivers/gpio/header.cpp at 5b8e1906.
#![allow(
    unsafe_code,
    reason = "IOService interrupts and the routed RP1 acknowledgment"
)]

use core::ffi::c_void;

type Object = *mut c_void;
pub type Handler = unsafe extern "C" fn(Object, Object, Object, i32);

// SAFETY: The four IOService operations match darwin_abi.hpp at 5b8e1906.
// Each successful registration retains the handler and argument for the boot.
unsafe extern "C" {
    fn kpi_IOService_registerInterrupt(
        service: Object,
        vector: i32,
        target: Object,
        handler: Handler,
        argument: Object,
    ) -> i32;
    fn kpi_IOService_enableInterrupt(service: Object, vector: i32) -> i32;
    fn kpi_IOService_disableInterrupt(service: Object, vector: i32) -> i32;
    fn kpi_IOService_unregisterInterrupt(service: Object, vector: i32) -> i32;
}

const fn source(vector: u32) -> u32 {
    match vector {
        0 => 0,
        1 => 25,
        9 => 8,   // I²C1
        10 => 19, // SPI0
        _ => 40_u32.wrapping_add(vector),
    }
}

const _: () = {
    assert!(source(9) == 8 && source(10) == 19);
    assert!(source(5) == 45);
};

/// # Safety
/// Supply the boot-lifetime RP1 MSI service or null and lend its enabled
/// mask exclusively during header startup. The handler and its argument
/// must be ready for an IRQ from the moment the vector is enabled.
pub unsafe fn route(
    nub: Object,
    enabled: &mut u32,
    vector: u32,
    handler: Handler,
    argument: Object,
) -> bool {
    if !matches!(vector, 0..=5 | 9 | 10) || nub.is_null() || *enabled & (1 << vector) != 0 {
        return false;
    }
    let index = vector as i32;
    // SAFETY: The live IOService is also the handler's target. Roll back
    // completed steps in reverse order before returning a failed route.
    unsafe {
        if kpi_IOService_registerInterrupt(nub, index, nub, handler, argument) != 0 {
            return false;
        }
        if kpi_IOService_enableInterrupt(nub, index) != 0 {
            kpi_IOService_unregisterInterrupt(nub, index);
            return false;
        }
        if !pectin_platform_rp1::route(source(vector), vector, true, 1) {
            kpi_IOService_disableInterrupt(nub, index);
            kpi_IOService_unregisterInterrupt(nub, index);
            return false;
        }
    }
    *enabled |= 1 << vector;
    true
}

/// # Safety
/// Acknowledge only the handler's own vector after RP1 interrupt setup.
pub unsafe fn acknowledge(vector: u32) {
    // SAFETY: The IRQ source is derived from the same vector used for routing.
    unsafe { pectin_platform_rp1::acknowledge(source(vector)) }
}
