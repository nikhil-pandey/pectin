//! IOKit and CoreFoundation bindings for the NVMe SMART plug-in.
#![allow(unsafe_code, reason = "CF object ownership and COM interface dispatch")]

use crate::iokit::Service;
use std::ffi::{CStr, c_char, c_void};
use std::mem::offset_of;
use std::ptr::{null, null_mut};

type Object = *const c_void;
type Plugin = *mut *const Unknown;
type Device = *mut *const Health;

#[repr(C)]
struct UuidBytes([u8; 16]);

// CFPlugInCOM.h, IUNKNOWN_C_GUTS. The UUID travels by value.
#[repr(C)]
struct Unknown {
    reserved: *mut c_void,
    query: unsafe extern "C" fn(*mut c_void, UuidBytes, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "C" fn(*mut c_void) -> u32,
    release: unsafe extern "C" fn(*mut c_void) -> u32,
}

// Interface prefix used by Stats and smartmontools, as in nvme_smart.c.
#[repr(C)]
struct Health {
    base: Unknown,
    version: u16,
    revision: u16,
    read_health: unsafe extern "C" fn(*mut c_void, *mut c_void) -> i32,
    identify: unsafe extern "C" fn(*mut c_void, *mut c_void, u32) -> i32,
    reserved: [u64; 2],
    log_page: unsafe extern "C" fn(*mut c_void, *mut c_void, u32, u32) -> i32,
}

const _: () = {
    assert!(size_of::<UuidBytes>() == 16 && align_of::<UuidBytes>() == 1);
    assert!(size_of::<Unknown>() == 32 && offset_of!(Unknown, query) == 8);
    assert!(offset_of!(Unknown, release) == 24);
    assert!(size_of::<Health>() == 80 && offset_of!(Health, version) == 32);
    assert!(offset_of!(Health, read_health) == 40);
    assert!(offset_of!(Health, identify) == 48);
    assert!(offset_of!(Health, log_page) == 72);
};

// SAFETY: IOKitLib.h and IOCFPlugIn.h define 32-bit service names, status
// and score. IOCreatePlugInInterfaceForService returns a pointer to a vtable pointer.
unsafe extern "C" {
    fn IOBSDNameMatching(port: u32, options: u32, name: *const c_char) -> *mut c_void;
    fn IORegistryEntryCreateCFProperty(
        entry: u32,
        key: Object,
        allocator: Object,
        options: u32,
    ) -> Object;
    fn IOCreatePlugInInterfaceForService(
        service: u32,
        client: Object,
        interface: Object,
        plugin: &mut Plugin,
        score: &mut i32,
    ) -> i32;
    fn IODestroyPlugInInterface(plugin: Plugin) -> i32;
}

// SAFETY: CFBase.h, CFString.h and CFUUID.h define opaque references,
// one-byte Boolean and CFUUIDBytes with sixteen consecutive bytes.
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanTrue: Object;
    fn CFEqual(lhs: Object, rhs: Object) -> u8;
    fn CFRelease(value: Object);
    fn CFStringCreateWithCString(allocator: Object, text: *const c_char, encoding: u32) -> Object;
    fn CFUUIDCreateFromString(allocator: Object, text: Object) -> Object;
    fn CFUUIDGetUUIDBytes(uuid: Object) -> UuidBytes;
    fn CFUUIDGetConstantUUIDWithBytes(
        allocator: Object,
        b0: u8,
        b1: u8,
        b2: u8,
        b3: u8,
        b4: u8,
        b5: u8,
        b6: u8,
        b7: u8,
        b8: u8,
        b9: u8,
        b10: u8,
        b11: u8,
        b12: u8,
        b13: u8,
        b14: u8,
        b15: u8,
    ) -> Object;
}

struct Owned(Object);

impl Owned {
    fn string(text: &CStr) -> Option<Self> {
        // SAFETY: The terminated string is borrowed for the call and copied
        // using kCFStringEncodingUTF8 with the default allocator.
        let value = unsafe { CFStringCreateWithCString(null(), text.as_ptr(), 0x0800_0100) };
        (!value.is_null()).then(|| Self(value))
    }

    fn uuid(text: &CStr) -> Option<Self> {
        let string = Self::string(text)?;
        // SAFETY: The temporary string outlives UUID construction.
        let value = unsafe { CFUUIDCreateFromString(null(), string.0) };
        (!value.is_null()).then(|| Self(value))
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: The wrapper owns exactly one non-null Create result.
        unsafe { CFRelease(self.0) }
    }
}

pub(super) fn block_device(name: &CStr) -> Option<Service> {
    // SAFETY: The name lives through dictionary creation. The lookup owns
    // the returned dictionary and uses the default IOKit port.
    let mut entry = unsafe { Service::matching(IOBSDNameMatching(0, 0, name.as_ptr())) }?;
    while !entry.conforms(c"IOBlockStorageDevice") {
        entry = entry.parent()?;
    }
    Some(entry)
}

pub(super) fn capable(disk: &Service) -> bool {
    let Some(key) = Owned::string(c"NVMe SMART Capable") else {
        return false;
    };
    // SAFETY: The owned key and disk are live while copying the property.
    let value = unsafe { IORegistryEntryCreateCFProperty(disk.port(), key.0, null(), 0) };
    if value.is_null() {
        return false;
    }
    let capable = Owned(value);
    // SAFETY: Both the property and the framework boolean are live CF objects.
    unsafe { CFEqual(capable.0, kCFBooleanTrue) != 0 }
}

pub(super) struct Smart {
    device: Device,
    plugin: Plugin,
    disk: Service,
    interface: Owned,
    client: Owned,
}

impl Smart {
    pub fn open(disk: Service) -> Result<Self, i32> {
        let client = Owned::uuid(c"AA0FA6F9-C2D6-457F-B10B-59A13253292F").ok_or(0)?;
        let interface = Owned::uuid(c"CCD1DB19-FD9A-4DAF-BF95-12454B230AB6").ok_or(0)?;
        let mut smart = Self {
            device: null_mut(),
            plugin: null_mut(),
            disk,
            interface,
            client,
        };
        // SAFETY: The kIOCFPlugInInterfaceID constant from IOCFPlugIn.h is
        // borrowed. Both output slots are exclusive and the service is live.
        let mut status = unsafe {
            let plugin_id = CFUUIDGetConstantUUIDWithBytes(
                null(),
                0xC2,
                0x44,
                0xE8,
                0x58,
                0x10,
                0x9C,
                0x11,
                0xD4,
                0x91,
                0xD4,
                0x00,
                0x50,
                0xE4,
                0xC6,
                0x42,
                0x6F,
            );
            let mut score = 0;
            IOCreatePlugInInterfaceForService(
                smart.disk.port(),
                smart.client.0,
                plugin_id,
                &mut smart.plugin,
                &mut score,
            )
        };
        if status == 0 && !smart.plugin.is_null() {
            // SAFETY: The IOKit plug-in exposes IUnknown. QueryInterface
            // supplies the health table identified by this UUID and one reference.
            status = unsafe {
                ((**smart.plugin).query)(
                    smart.plugin.cast(),
                    CFUUIDGetUUIDBytes(smart.interface.0),
                    (&raw mut smart.device).cast(),
                )
            };
        }
        if status != 0 || smart.device.is_null() {
            return Err(status);
        }
        Ok(smart)
    }

    pub fn read_health(&mut self, bytes: &mut [u8; 512]) -> i32 {
        // SAFETY: A live SMART interface writes one 512-byte health page.
        unsafe { ((**self.device).read_health)(self.device.cast(), bytes.as_mut_ptr().cast()) }
    }

    pub fn identify(&mut self, bytes: &mut [u8; 4096], namespace: u32) -> i32 {
        // SAFETY: Identify writes one complete 4096-byte record synchronously.
        unsafe {
            ((**self.device).identify)(self.device.cast(), bytes.as_mut_ptr().cast(), namespace)
        }
    }

    pub fn log_page(&mut self, bytes: &mut [u8; 512]) -> i32 {
        let words_minus_one = (bytes.len() / 4 - 1) as u32;
        // SAFETY: Log page 2 uses a zero-based dword count matching the array.
        unsafe {
            ((**self.device).log_page)(
                self.device.cast(),
                bytes.as_mut_ptr().cast(),
                2,
                words_minus_one,
            )
        }
    }
}

impl Drop for Smart {
    fn drop(&mut self) {
        // SAFETY: Release any acquired interface first, then destroy the
        // plug-in. Rust subsequently drops disk, interface and client in order.
        unsafe {
            if !self.device.is_null() {
                ((**self.device).base.release)(self.device.cast());
            }
            if !self.plugin.is_null() {
                IODestroyPlugInInterface(self.plugin);
            }
        }
    }
}
