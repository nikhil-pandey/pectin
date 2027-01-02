//! Stationary pthread and unfair lock storage for the command stream,
//! damage table and compositor. compositor_abi.c checks the SDK layouts.
//! The standalone stream uses these same initializers without a C runtime
//! object. Only the platform functions may access the contents after init.
#![forbid(unsafe_code)]

#[repr(transparent)]
pub(crate) struct Mutex([u64; 8]);

#[repr(transparent)]
pub(crate) struct Condition([u64; 6]);

// Darwin puts a signed long signature before the opaque zeroed bytes.
// Linux's default pthread initializers are entirely zero. The mutex slot
// accommodates both LP64 glibc sizes and Darwin's 64-byte record.
#[cfg(target_vendor = "apple")]
pub(crate) const MUTEX: Mutex = Mutex([0x32aaaba7, 0, 0, 0, 0, 0, 0, 0]);
#[cfg(not(target_vendor = "apple"))]
pub(crate) const MUTEX: Mutex = Mutex([0; 8]);

#[cfg(target_vendor = "apple")]
pub(crate) const CONDITION: Condition = Condition([0x3cb0b1bb, 0, 0, 0, 0, 0]);
#[cfg(not(target_vendor = "apple"))]
pub(crate) const CONDITION: Condition = Condition([0; 6]);

// Darwin uses os_unfair_lock for the two stream locks and the damage
// table. The Linux fixture calls pthread_mutex_lock for stream operations.
#[cfg(target_vendor = "apple")]
#[repr(transparent)]
pub(crate) struct StreamLock(u32);
#[cfg(target_vendor = "apple")]
pub(crate) const STREAM_LOCK: StreamLock = StreamLock(0);

#[cfg(not(target_vendor = "apple"))]
pub(crate) type StreamLock = Mutex;
#[cfg(not(target_vendor = "apple"))]
pub(crate) const STREAM_LOCK: StreamLock = MUTEX;

const _: () = {
    assert!(size_of::<Mutex>() == 64 && align_of::<Mutex>() == 8);
    assert!(size_of::<Condition>() == 48 && align_of::<Condition>() == 8);
    #[cfg(target_vendor = "apple")]
    assert!(size_of::<StreamLock>() == 4 && align_of::<StreamLock>() == 4);
};
