//! AppleSMC user-client methods from drivers/sensors/smc_pi5.cpp at ebba80a8.

use super::sys::*;
use super::{STATE, construct, method};
use crate::{fan_driver, smc::Data, smc_requests};
use core::ffi::c_void;
use core::{mem, ptr};
use pectin_kernel_iokit::ExternalMethodArguments;

pub(super) const SIZE: u32 = 0x200;
pub(super) const UNSUPPORTED: i32 = 0xe000_02c7u32 as i32;
const BAD_ARGUMENT: i32 = 0xe000_02c2u32 as i32;
const NO_MEMORY: i32 = 0xe000_02bdu32 as i32;
const ERROR: i32 = 0xe000_02bcu32 as i32;

unsafe extern "C" fn meta(_: *const c_void) -> *const c_void {
    // SAFETY: STATE precedes the first user client and lives for the boot.
    unsafe { (&raw const (*STATE).client_meta).cast() }
}

unsafe extern "C" fn destroy(client: Object) {
    fan_driver::release(client as usize);
    // SAFETY: The original D1 method is saved before installing our
    // override. The base class destructor does not free the allocation.
    unsafe {
        if !STATE.is_null() && (*STATE).base_destroy != 0 {
            let base = mem::transmute::<u64, unsafe extern "C" fn(Object)>((*STATE).base_destroy);
            base(client);
        }
    }
}

unsafe extern "C" fn delete(client: Object) {
    // SAFETY: Only instances allocated by new_client receive this D0 method.
    unsafe {
        destroy(client);
        kpi_IOFreeData(client, SIZE as usize)
    }
}

unsafe extern "C" fn close(client: Object) -> i32 {
    fan_driver::release(client as usize);
    // SAFETY: The closing client remains live throughout termination.
    unsafe {
        kpi_IOService_terminate(client, 0);
    }
    0
}

unsafe extern "C" fn external(
    client: Object,
    selector: u32,
    args: *mut ExternalMethodArguments,
    _: Object,
    _: Object,
    _: Object,
) -> i32 {
    if args.is_null() {
        return BAD_ARGUMENT;
    }
    match selector {
        0 => return 0,
        1 => {
            fan_driver::release(client as usize);
            return 0;
        }
        2 => {}
        _ => return UNSUPPORTED,
    }
    // SAFETY: IOUserClient lends the argument record and its inline
    // buffers for the call. Snapshot before writing to allow overlap.
    // The checked 80-byte Data layout contains only integer fields.
    unsafe {
        let bytes = size_of::<Data>() as u32;
        let source = (*args).input;
        let target = (*args).output;
        if source.is_null()
            || (*args).input_size < bytes
            || target.is_null()
            || (*args).output_size < bytes
        {
            return BAD_ARGUMENT;
        }
        // Keep both unaligned transfers byte-wise. A bulk copy can pull
        // in the freestanding memcpy that clobbers XNU's reserved x18.
        let mut input = mem::MaybeUninit::<Data>::uninit();
        let snapshot = input.as_mut_ptr().cast::<u8>();
        for index in 0..size_of::<Data>() {
            snapshot.add(index).write(source.add(index).read_volatile());
        }
        let mut output = Data::default();
        let status = smc_requests::command(client as usize, input.assume_init_ref(), &mut output);
        if status != 0 {
            return status;
        }
        let reply = (&raw const output).cast::<u8>();
        for index in 0..size_of::<Data>() {
            target.add(index).write_volatile(reply.add(index).read());
        }
        (*args).output_size = bytes;
        0
    }
}

pub(super) unsafe fn install(table: *mut u64, slots: &[u32; 6]) {
    let [_, d0, d1, get_meta, client_close, dispatch] = *slots;
    // SAFETY: The shared IOUserClient table indices are release-checked.
    // No instance can use this table until the parent is published.
    unsafe {
        (*STATE).base_destroy = table.add(d1 as usize).read();
        method(table, d1, destroy as *const ());
        method(table, d0, delete as *const ());
        method(table, get_meta, meta as *const ());
        method(table, client_close, close as *const ());
        method(table, dispatch, external as *const ());
    }
}

pub(super) unsafe extern "C" fn new_client(
    service: Object,
    task: Object,
    security: Object,
    kind: u32,
    props: Object,
    out: *mut Object,
) -> i32 {
    // SAFETY: The caller provides a writable handler slot and borrows the
    // owning task, security identity and properties for initialization.
    // Publish the reference only after attach and start both succeed.
    unsafe {
        if out.is_null() || STATE.is_null() || (*STATE).client_table.is_null() {
            return BAD_ARGUMENT;
        }
        let obj = kpi_IOMallocData(SIZE as usize);
        if obj.is_null() {
            return NO_MEMORY;
        }
        construct(
            obj,
            SIZE,
            &raw const (*STATE).client_meta,
            (*STATE).client_table,
            kpi_IOUserClient_ctor,
        );
        if !kpi_IOUserClient_initWithTask4(obj, task, security, kind, props)
            || !kpi_IOService_attach(obj, service)
            || !kpi_IOService_start(obj, service)
        {
            kpi_OSObject_release(obj);
            return ERROR;
        }
        out.write(obj);
        0
    }
}

pub(super) unsafe extern "C" fn without_properties(
    service: Object,
    task: Object,
    security: Object,
    kind: u32,
    out: *mut Object,
) -> i32 {
    // SAFETY: The four-argument form omits only the optional properties.
    unsafe { new_client(service, task, security, kind, ptr::null_mut(), out) }
}
