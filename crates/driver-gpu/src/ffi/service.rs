//! XNU construction, client setup and lifecycle entry points for v3d_service.cpp.
use crate::performance::{self, Clients};
use crate::service::{self, Claim, Object, Publication};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::ptr;

type Meta = *const c_void;
type Constructor = unsafe extern "C" fn(Object, Meta);

const TASK_OFFSET: usize = 0x180;
const CLIENT_BYTES: usize = 0x200;

#[repr(C)]
struct ClientInit {
    task: Object,
    security: Object,
    kind: u32,
    properties: Object,
    lock: Object,
    clients: *mut Clients,
}

const _: () = {
    assert!(size_of::<ClientInit>() == 48 && align_of::<ClientInit>() == 8);
    assert!(offset_of!(ClientInit, task) == 0 && offset_of!(ClientInit, security) == 8);
    assert!(offset_of!(ClientInit, kind) == 16 && offset_of!(ClientInit, properties) == 24);
    assert!(offset_of!(ClientInit, lock) == 32 && offset_of!(ClientInit, clients) == 40);
    assert!(TASK_OFFSET + size_of::<Object>() <= CLIENT_BYTES);
};

// SAFETY: These native kernel imports match kernel/runtime/darwin_abi.hpp.
unsafe extern "C" {
    fn kpi_IOMallocData(bytes: usize) -> Object;
    fn kpi_OSMetaClass_instanceConstructed(meta: Meta);
    fn kpi_IOUserClient_ctor(client: Object, meta: Meta);
    fn kpi_IOUserClient_initWithTask4(
        client: Object,
        task: Object,
        security: Object,
        kind: u32,
        properties: Object,
    ) -> bool;
    fn kpi_IOService_attach(client: Object, provider: Object) -> bool;
    fn kpi_IOService_start(client: Object, provider: Object) -> bool;
    fn kpi_OSObject_release(client: *const c_void);
    fn kpi_IOLockLock(lock: Object);
    fn kpi_IOLockUnlock(lock: Object);
}

/// # Safety
/// Supply the complete XNU table including its prefix, an exclusive destination
/// and a disjoint, boot-lived allocator. Override only the declared slots.
unsafe fn prepare(
    methods: *mut *mut u64,
    base: *const u64,
    count: u32,
    allocate: impl FnOnce(usize) -> Object,
    configure: impl FnOnce(*mut u64),
) -> bool {
    // SAFETY: The source and allocator meet the IOKit method table contract.
    let table = unsafe { pectin_kernel_iokit::clone_vtable(base, count, allocate) };
    if table.is_null() {
        return false;
    }
    configure(table);
    // SAFETY: The new table is ready and the caller owns the destination.
    unsafe { methods.write(table) };
    true
}

/// # Safety
/// The constructor matches the registered metaclass and the instance size.
/// The allocator provides fresh, pointer-aligned storage for at least one word.
/// Construction leaves the object alive for vptr installation and notification.
unsafe fn create(
    meta: Meta,
    methods: *const u64,
    bytes: usize,
    allocate: impl FnOnce(usize) -> Object,
    construct: impl FnOnce(Object, Meta),
    constructed: impl FnOnce(Meta),
) -> Object {
    if methods.is_null() {
        return ptr::null_mut();
    }
    let object = allocate(bytes);
    if object.is_null() {
        return object;
    }
    // SAFETY: The allocator supplied the full instance with exclusive access.
    unsafe { object.cast::<u8>().write_bytes(0, bytes) };
    construct(object, meta);
    // SAFETY: IOService and its subclasses have their vptr at offset zero.
    unsafe { object.cast::<*const u64>().write(methods) };
    constructed(meta);
    object
}

// SAFETY: The kernel calls during single-threaded class installation. Each
// override receives a private table and uses the matching base slot numbers.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpu_prepare_service(
    methods: *mut *mut u64,
    base: *const u64,
    count: u32,
    configure: unsafe extern "C" fn(*mut u64),
) -> bool {
    // SAFETY: IOMallocData provides disjoint storage for the complete table.
    unsafe {
        prepare(
            methods,
            base,
            count,
            |n| kpi_IOMallocData(n),
            |m| configure(m),
        )
    }
}

/// # Safety
/// Supply a registered class, its live method table and matching base
/// constructor. The instance size must include all inherited fields.
unsafe fn instantiate(meta: Meta, methods: *const u64, bytes: usize, ctor: Constructor) -> Object {
    // SAFETY: The same class is used to construct and account the instance.
    unsafe {
        create(
            meta,
            methods,
            bytes,
            |n| kpi_IOMallocData(n),
            |obj, class| ctor(obj, class),
            |class| kpi_OSMetaClass_instanceConstructed(class),
        )
    }
}

// SAFETY: The native service passes the class it registered and its exact
// size, base constructor and installed table, as required by instantiate.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpu_create_service(
    meta: Meta,
    methods: *const u64,
    bytes: usize,
    ctor: Constructor,
) -> Object {
    // SAFETY: The arguments belong to the same service class.
    unsafe { instantiate(meta, methods, bytes, ctor) }
}

/// # Safety
/// The client is a live IOAccelV3DUserClient. The task, optional dictionary,
/// security context and optional lock-protected usage table survive this call.
unsafe fn initialize(client: Object, args: &ClientInit) -> bool {
    // SAFETY: The super implementation receives the original IOKit arguments.
    if !unsafe {
        kpi_IOUserClient_initWithTask4(client, args.task, args.security, args.kind, args.properties)
    } {
        return false;
    }
    // SAFETY: The aligned task field belongs to this subclass and is written
    // before the instance is transferred to IOKit.
    unsafe {
        client
            .byte_add(TASK_OFFSET)
            .cast::<Object>()
            .write(args.task)
    };
    if !args.lock.is_null() && !args.clients.is_null() {
        // SAFETY: The lock serializes all accesses to the initialized 64 slots.
        // The exclusive borrow ends before unlocking.
        unsafe {
            kpi_IOLockLock(args.lock);
            performance::register(&mut *args.clients, client);
            kpi_IOLockUnlock(args.lock);
        }
    }
    true
}

// SAFETY: The native virtual method passes its live client and initialization arguments.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpu_initialize_client(client: Object, args: &ClientInit) -> bool {
    // SAFETY: The virtual method meets initialize's contract.
    unsafe { initialize(client, args) }
}

// SAFETY: The provider passes its registered user client class, live arguments
// and either a null reply or one exclusive, possibly uninitialized output slot.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_gpu_open_client(
    meta: Meta,
    methods: *const u64,
    provider: Object,
    reply: *mut MaybeUninit<Object>,
    args: &ClientInit,
) -> i32 {
    // SAFETY: The provider outlives the synchronous attach/start transaction.
    // On failure the only owned reference is released once. On success it
    // transfers through the reply slot with the initialized task and vptr.
    unsafe {
        service::open(
            provider,
            reply.as_mut(),
            || instantiate(meta, methods, CLIENT_BYTES, kpi_IOUserClient_ctor),
            |client| initialize(client, args),
            |client, parent| kpi_IOService_attach(client, parent),
            |client, parent| kpi_IOService_start(client, parent),
            |client| kpi_OSObject_release(client),
        )
    }
}

static LIVE: Publication = Publication::new();

// SAFETY: register_service has a single publication slot per boot.
#[unsafe(no_mangle)]
extern "C" fn pectin_gpu_claim_service() -> Claim {
    LIVE.claim()
}

// SAFETY: Only the caller granted Claim::Build commits its result.
#[unsafe(no_mangle)]
extern "C" fn pectin_gpu_finish_service(instance: Object) {
    LIVE.finish(instance);
}

// SAFETY: The published service remains installed for the rest of this boot.
#[unsafe(no_mangle)]
extern "C" fn pectin_gpu_current_service() -> Object {
    LIVE.current()
}

#[cfg(test)]
mod tests;
