//! IOUserClient methods and GPIO dispatch from drivers/gpio/header.cpp at 7c25e93f.
#![allow(
    unsafe_code,
    reason = "IOKit virtual methods and fixed-size client buffers"
)]

use crate::bus;
use crate::controller::{
    self, BAD_ARGUMENT, Controller, NOT_OPEN, Object, Reply, Request, ServiceGuard, UNSUPPORTED,
};
use crate::pins::{PIN_COUNT, Pin};
use crate::requests::{
    self, CLAIM, EDGES, GPIO, I2C, I2C_TRANSFER, INVENTORY, READ, RELEASE, SPI, SPI_TRANSFER,
    VERSION, WATCH, WRITE,
};
use core::ffi::{c_char, c_void};
use core::mem::{MaybeUninit, offset_of};
use core::ptr;

const NO_MEMORY: i32 = 0xe000_02bdu32 as i32;
const NOT_PRIVILEGED: i32 = 0xe000_02c1u32 as i32;
const EXCLUSIVE: i32 = 0xe000_02c5u32 as i32;
const NOT_READY: i32 = 0xe000_02d8u32 as i32;
const OFFLINE: i32 = 0xe000_02d9u32 as i32;
const ABORTED: i32 = 0xe000_02ebu32 as i32;
const ERROR: i32 = 0xe000_02bcu32 as i32;

// SAFETY: 26B131 prototypes from darwin_abi.hpp. The release binding
// supplies the original IOUserClient table including both prefix words.
unsafe extern "C" {
    static kpi_vtable_IOUserClient: u64;
    fn kpi_IOMallocData(bytes: usize) -> Object;
    fn kpi_IOFreeData(instance: Object, bytes: usize);
    fn kpi_IOUserClient_ctor(instance: Object, class: *const c_void);
    fn kpi_IOUserClient_clientHasPrivilege(token: Object, privilege: *const c_char) -> i32;
    fn kpi_IOUserClient_initWithTask4(
        instance: Object,
        task: Object,
        security: Object,
        kind: u32,
        properties: Object,
    ) -> bool;
    fn kpi_OSMetaClass_instanceConstructed(class: *const c_void);
    fn kpi_IOService_attach(instance: Object, parent: Object) -> bool;
    fn kpi_IOService_start(instance: Object, parent: Object) -> bool;
    fn kpi_IOService_detach(instance: Object, parent: Object);
    fn kpi_IOService_terminate(instance: Object, options: u32) -> bool;
    fn kpi_OSObject_release(instance: *const c_void);
    fn kpi_kauth_getuid() -> u32;
}

// The 26B131 IOExternalMethodArguments layout in kernel/runtime/darwin_abi.hpp.
#[repr(C)]
pub(super) struct Arguments {
    version: u32,
    selector: u32,
    async_wake_port: u32,
    async_reference: *mut u64,
    async_reference_count: u32,
    scalar_input: *const u64,
    scalar_input_count: u32,
    input: *const u8,
    input_size: u32,
    input_descriptor: Object,
    scalar_output: *mut u64,
    scalar_output_count: u32,
    output: *mut u8,
    output_size: u32,
    output_descriptor: Object,
    maximum_size: u32,
}

#[repr(C)]
struct Connection {
    port: u8,
    closed: bool,
    local_user: bool,
}

const _: () = {
    assert!(size_of::<Connection>() == 3 && align_of::<Connection>() == 1);
    assert!(offset_of!(Connection, closed) == 1 && offset_of!(Connection, local_user) == 2);
    assert!(size_of::<Arguments>() == 120 && align_of::<Arguments>() == 8);
    assert!(
        offset_of!(Arguments, async_wake_port) == 8
            && offset_of!(Arguments, scalar_input_count) == 40
    );
    assert!(offset_of!(Arguments, input) == 48 && offset_of!(Arguments, input_size) == 56);
    assert!(
        offset_of!(Arguments, input_descriptor) == 64
            && offset_of!(Arguments, scalar_output_count) == 80
    );
    assert!(offset_of!(Arguments, output) == 88 && offset_of!(Arguments, output_size) == 96);
    assert!(offset_of!(Arguments, output_descriptor) == 104);
};

struct Client {
    board: &'static Controller,
    object: Object,
    connection: *mut Connection,
}

impl Client {
    unsafe fn new(object: Object) -> Self {
        // SAFETY: Only these constructed clients enter the methods. Their
        // allocation includes 16 extra bytes. Use its final three bytes,
        // without borrowing the base object or any concurrently read field.
        unsafe {
            let board = controller::board();
            let offset = board.client_bytes as usize - size_of::<Connection>();
            Self {
                board,
                object,
                connection: object.cast::<u8>().add(offset).cast(),
            }
        }
    }

    fn port(&self) -> u8 {
        // SAFETY: The interface is immutable after construction.
        unsafe { (*self.connection).port }
    }

    fn closed(&self, _: &ServiceGuard<'_>) -> bool {
        // SAFETY: Both close and dispatch hold this controller's IOLock.
        unsafe { (*self.connection).closed }
    }

    fn release(&self, guard: &mut ServiceGuard<'_>, pin: Pin) {
        if !guard.claims().owns(pin, self.object) {
            return;
        }
        let edges = &self.board.edges;
        if edges.watched(guard, pin) {
            edges.watch(guard, pin, false);
        }
        guard
            .claims()
            .release(&mut &edges.bank, pin.number(), self.object);
    }

    fn reclaim(&self) {
        let mut guard = self.board.enter();
        if self.closed(&guard) {
            return;
        }
        // SAFETY: The service lock serializes the one-way close transition.
        unsafe { (*self.connection).closed = true };
        if self.port() == GPIO {
            for number in 0..PIN_COUNT {
                if let Some(pin) = Pin::new(number) {
                    self.release(&mut guard, pin);
                }
            }
        }
    }

    fn dispatch(&self, op: u32, request: &Request, out: &mut Reply) -> i32 {
        let b = self.board;
        let mut guard = b.enter();
        if self.closed(&guard) {
            return NOT_OPEN;
        }
        out.version = VERSION;
        let config = &b.plan.config;
        let r = &request.header;
        let mut bank = &b.edges.bank;
        match op {
            INVENTORY => {
                let claims = guard.claims();
                let info = requests::inventory(
                    self.port(),
                    claims.reserved,
                    claims.used,
                    b.enabled,
                    config.i2c_hz,
                    config.spi_hz,
                );
                out.reserved = info.reserved;
                out.claimed = info.claimed;
                out.interrupts = info.interrupts;
                out.i2c_hz = info.i2c_hz;
                out.spi_mask = info.spi_mask;
                return 0;
            }
            I2C_TRANSFER => {
                if config.i2c_hz == 0 {
                    return OFFLINE;
                }
                return bus::transfer(
                    &b.wire,
                    b.enabled,
                    config.bus_clock,
                    config.i2c_hz,
                    request,
                    out,
                );
            }
            SPI_TRANSFER => {
                let Some(&maximum) = config.spi_hz.get(r.target as usize) else {
                    return BAD_ARGUMENT;
                };
                if maximum == 0 {
                    return OFFLINE;
                }
                if b.targets().any(|target| {
                    target.spi
                        && u32::from(target.address) == r.target
                        && u32::from(target.mode) != r.mode
                }) {
                    return BAD_ARGUMENT;
                }
                return bus::exchange(
                    &b.ssi,
                    b.enabled,
                    &bank.rio,
                    config.bus_clock,
                    maximum,
                    request,
                    out,
                );
            }
            CLAIM => {
                let output = (r.direction != 0).then_some(r.level != 0);
                return if guard
                    .claims()
                    .claim(&mut bank, r.target, self.object, r.bias, output)
                {
                    0
                } else {
                    EXCLUSIVE
                };
            }
            _ => {}
        }
        let Some(pin) = Pin::new(r.target) else {
            return BAD_ARGUMENT;
        };
        if !guard.claims().owns(pin, self.object) {
            return NOT_OPEN;
        }
        match op {
            READ => out.level = bank.level(pin),
            WRITE => {
                if !guard.claims().output(pin) {
                    return BAD_ARGUMENT;
                }
                pin.set(&mut bank, r.level != 0);
            }
            RELEASE => self.release(&mut guard, pin),
            WATCH => {
                if b.enabled & 1 == 0 {
                    return OFFLINE;
                }
                if guard.claims().output(pin) {
                    return BAD_ARGUMENT;
                }
                b.edges.watch(&guard, pin, r.level != 0);
            }
            _ => return UNSUPPORTED,
        }
        0
    }

    fn collect(&self, request: &Request, out: &mut Reply) -> i32 {
        let Some(pin) = Pin::new(request.header.target) else {
            return BAD_ARGUMENT;
        };
        let timeout = request.header.timeout_ms;
        let deadline = controller::deadline(u64::from(timeout) * 1_000_000);
        let mut wait = timeout != 0;
        loop {
            let result = {
                let mut guard = self.board.enter();
                if self.closed(&guard) || !guard.claims().owns(pin, self.object) {
                    return NOT_OPEN;
                }
                let edges = &self.board.edges;
                if !edges.watched(&guard, pin) {
                    return NOT_READY;
                }
                let Some(result) = edges.collect(&guard, pin, wait, deadline, out) else {
                    return 0;
                };
                result
            };
            // Both guards have dropped. Recheck ownership after every
            // wake and consume even an empty record after a timeout.
            match controller::block(result) {
                0 => {}
                1 => wait = false,
                _ => return ABORTED,
            }
        }
    }
}

pub(super) unsafe extern "C" fn invoke(
    object: Object,
    op: u32,
    args: *mut Arguments,
    _: Object,
    _: Object,
    _: Object,
) -> i32 {
    if args.is_null() {
        return BAD_ARGUMENT;
    }
    // SAFETY: XNU supplies the initialized synchronous dispatch fields.
    // Reject descriptors and all sizes except the two exact RP1IO.h records.
    if unsafe {
        (*args).scalar_input_count != 0
            || (*args).scalar_output_count != 0
            || (*args).async_wake_port != 0
            || !(*args).input_descriptor.is_null()
            || !(*args).output_descriptor.is_null()
            || (*args).input.is_null()
            || (*args).output.is_null()
            || (*args).input_size as usize != size_of::<Request>()
            || (*args).output_size as usize != size_of::<Reply>()
    } {
        return BAD_ARGUMENT;
    }
    // SAFETY: The live instance and immutable credential bit are retained
    // for this invocation, including while waiting for edge events.
    let client = unsafe { Client::new(object) };
    if !requests::accepts(client.port(), op) {
        return UNSUPPORTED;
    }
    // SAFETY: The constructor fixes the local-user bit before publication.
    let (local, uid) = unsafe { ((*client.connection).local_user, kpi_kauth_getuid()) };
    if !requests::permits(op, local, uid) {
        return NOT_PRIVILEGED;
    }

    let mut input = MaybeUninit::<Request>::uninit();
    // SAFETY: Copy the complete request before accessing the reply. The
    // XNU buffers can be unaligned. Byte copies avoid a freestanding
    // memcpy that uses XNU's x18. Request contains only integer fields.
    let request = unsafe {
        let source = (*args).input;
        let target = input.as_mut_ptr().cast::<u8>();
        for index in 0..size_of::<Request>() {
            target.add(index).write_volatile(source.add(index).read());
        }
        input.assume_init_ref()
    };
    if !requests::valid(op, &request.header) {
        return BAD_ARGUMENT;
    }

    let mut reply = MaybeUninit::<Reply>::zeroed();
    // SAFETY: Zero is valid for each reply field. Full initialization
    // also clears all bytes beyond the transferred payload.
    let out = unsafe { reply.assume_init_mut() };
    let result = if op == EDGES {
        client.collect(request, out)
    } else {
        client.dispatch(op, request, out)
    };
    // SAFETY: Only successful requests copy the complete local reply to
    // the checked output range. Dispatch errors return an empty output.
    unsafe {
        if result == 0 {
            let source = ptr::from_ref(out).cast::<u8>();
            let target = (*args).output;
            for index in 0..size_of::<Reply>() {
                target.add(index).write_volatile(source.add(index).read());
            }
        } else {
            (*args).output_size = 0;
        }
    }
    result
}

pub(super) unsafe extern "C" fn close(object: Object) -> i32 {
    // SAFETY: The live object owns all of its claims through reclaim.
    unsafe {
        Client::new(object).reclaim();
        kpi_IOService_terminate(object, 0);
    }
    0
}

pub(super) unsafe extern "C" fn destroy(object: Object) {
    // SAFETY: D0 receives the allocation once. Invoke XNU's unmodified
    // D1 from the release table after reclaim and before freeing storage.
    unsafe {
        let client = Client::new(object);
        client.reclaim();
        let slot = 2 + client.board.destructor as usize;
        let method = (&raw const kpi_vtable_IOUserClient).add(slot).read();
        let base = core::mem::transmute::<u64, unsafe extern "C" fn(Object)>(method);
        base(object);
        kpi_IOFreeData(object, client.board.client_bytes as usize);
    }
}

unsafe fn create(
    provider: Object,
    task: Object,
    security: Object,
    kind: u32,
    properties: Object,
    handler: *mut Object,
) -> i32 {
    if handler.is_null() {
        return BAD_ARGUMENT;
    }
    // SAFETY: The kernel supplies a writable client slot. The service
    // can be opened only after class registration and vtable installation.
    let board = unsafe {
        handler.write(ptr::null_mut());
        controller::board()
    };
    if kind != 0 || provider.is_null() {
        return UNSUPPORTED;
    }
    let port = if provider == board.gpio.node() {
        GPIO
    } else if provider == board.i2c.node() {
        I2C
    } else if provider == board.spi.node() {
        SPI
    } else {
        return UNSUPPORTED;
    };
    // SAFETY: XNU allocates the checked superclass size plus the 16-byte
    // extension. Keep the original constructor and privilege check order.
    // On failure release the object through IOKit, detaching only after a
    // successful attach and a failed start.
    unsafe {
        let bytes = board.client_bytes as usize;
        let object = kpi_IOMallocData(bytes);
        if object.is_null() {
            return NO_MEMORY;
        }
        object.write_bytes(0, bytes);
        let class = board.client_class.get().cast();
        kpi_IOUserClient_ctor(object, class);
        let connection = Client::new(object).connection;
        (*connection).port = port;
        (*connection).local_user =
            kpi_IOUserClient_clientHasPrivilege(security, c"local".as_ptr()) == 0;
        object.cast::<*mut u64>().write(board.client_methods);
        kpi_OSMetaClass_instanceConstructed(class);
        if kpi_IOUserClient_initWithTask4(object, task, security, kind, properties)
            && kpi_IOService_attach(object, provider)
        {
            if kpi_IOService_start(object, provider) {
                handler.write(object);
                return 0;
            }
            kpi_IOService_detach(object, provider);
        }
        kpi_OSObject_release(object);
    }
    ERROR
}

pub(super) unsafe extern "C" fn open(
    provider: Object,
    task: Object,
    security: Object,
    kind: u32,
    properties: Object,
    handler: *mut Object,
) -> i32 {
    // SAFETY: The five-argument IOService slot supplies these Darwin fields.
    unsafe { create(provider, task, security, kind, properties, handler) }
}

pub(super) unsafe extern "C" fn basic(
    provider: Object,
    task: Object,
    security: Object,
    kind: u32,
    handler: *mut Object,
) -> i32 {
    // SAFETY: The four-argument slot omits the optional dictionary.
    unsafe { create(provider, task, security, kind, ptr::null_mut(), handler) }
}
