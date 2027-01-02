//! Root selection and delayed APFS volume-group publication.
use super::{Object, Retained, log, state, sys::*};
use crate::{boot, firmware::Firmware};
use core::{
    ffi::{CStr, c_char},
    ptr,
};

pub(super) fn install(record: &Firmware) -> bool {
    // SAFETY: The copied properties and selected dictionary stay owned
    // through the update. XNU copies the bounded XML into a new OSData.
    unsafe {
        let Some(chosen) = Retained::chosen() else {
            return false;
        };
        let existing = chosen.property(c"root-matching");
        let uuid = chosen.property(c"boot-uuid");
        let mut xml = [0; 256];
        let length = match boot::root_matching(
            &record.text,
            existing.is_some(),
            uuid.is_some(),
            &mut xml,
        ) {
            Err(selector) => {
                log(c"[pectin:boot] /chosen already selects root (%s); the recorded partition is not installed\n",&[selector.as_ptr() as u64]);
                return false;
            }
            Ok(length) => length,
        };
        chosen.set(c"root-matching", xml.as_ptr(), length)
    }
}

/// Build an owned IOMedia match for the recorded partition, if available.
///
/// # Safety
/// Run after startup selection. Supply a null pointer or an exclusive
/// writable buffer of `length` bytes. Release any non-null dictionary.
pub unsafe fn root_matching(label: *mut c_char, length: usize) -> Object {
    // SAFETY: The record is immutable after startup. The dictionaries
    // retain their contents. Only the completed match escapes this call.
    unsafe {
        let record = &state().record;
        if !record.recorded {
            return ptr::null_mut();
        }
        let matching = Retained::owned(kpi_IOService_serviceMatching(
            c"IOMedia".as_ptr(),
            ptr::null_mut(),
        ));
        let props = Retained::owned(kpi_OSDictionary_withCapacity(1));
        let uuid = Retained::owned(kpi_OSString_withCString(record.text.as_ptr().cast()));
        let (Some(matching), Some(props), Some(uuid)) = (matching, props, uuid) else {
            return ptr::null_mut();
        };
        if !kpi_OSDictionary_setObject(props.0, c"UUID".as_ptr(), uuid.0)
            || !kpi_OSDictionary_setObject(matching.0, c"IOPropertyMatch".as_ptr(), props.0)
        {
            return ptr::null_mut();
        }
        if !label.is_null() && length != 0 {
            let mut used = 0;
            for &byte in b"PARTUUID=".iter().chain(record.text.iter()) {
                if byte == 0 || used == length - 1 {
                    break;
                }
                label.add(used).write(byte as c_char);
                used += 1;
            }
            label.add(used).write(0);
        }
        core::mem::ManuallyDrop::new(matching).0
    }
}

fn find(matching: Retained, mut visit: impl FnMut(Object) -> bool) -> bool {
    // SAFETY: Both the dictionary and the iterator outlive every synchronous
    // borrow. A visitor that needs an entry beyond the call retains it.
    unsafe {
        let Some(iter) = Retained::owned(kpi_IOService_getMatchingServices(matching.0)) else {
            return false;
        };
        let collection = kpi_OSMetaClassBase_metaCast(iter.0, c"OSCollectionIterator".as_ptr());
        if collection.is_null() {
            return false;
        }
        loop {
            let entry = kpi_OSCollectionIterator_getNextObject(collection);
            if entry.is_null() {
                return false;
            }
            if visit(entry) {
                return true;
            }
        }
    }
}

fn string<R>(entry: Object, key: &CStr, action: impl FnOnce(*const c_char) -> R) -> Option<R> {
    // SAFETY: The entry is borrowed from the live iterator or a retained
    // IOMedia. Keep the property alive while reading its terminated string.
    unsafe {
        let property = Retained::owned(kpi_IORegistryEntry_copyProperty(entry, key.as_ptr()))?;
        let value = kpi_OSMetaClassBase_metaCast(property.0, c"OSString".as_ptr());
        if value.is_null() {
            return None;
        }
        let text = kpi_OSString_getCStringNoCopy(value);
        if text.is_null() {
            return None;
        }
        Some(action(text))
    }
}

/// # Safety
/// After startup, lend a terminated BSD name or null through this call.
pub unsafe fn root_resolved(name: *const c_char) -> u64 {
    // SAFETY: Retain the first entry before dropping its iterator and
    // release it after copying the registry ID and parsing its UUID.
    unsafe {
        if name.is_null() || name.read() == 0 {
            return 0;
        }
        let Some(matching) = Retained::owned(kpi_IOBSDNameMatching(name)) else {
            return 0;
        };
        let mut media = None;
        find(matching, |entry| {
            kpi_OSObject_retain(entry);
            media = Retained::owned(entry);
            true
        });
        let Some(media) = media else {
            log(
                c"[pectin:boot] BSD root %s: no IOMedia found\n",
                &[name as u64],
            );
            return 0;
        };
        let id = kpi_IORegistryEntry_getRegistryEntryID(media.0);
        let mut uuid = [0; 16];
        let valid = string(media.0, c"UUID", |text| {
            kpi_uuid_parse(text, &raw mut uuid) == 0
        }) == Some(true);
        drop(media);
        let mut text = [0; 37];
        if valid {
            boot::format_uuid(&uuid, &mut text)
        } else {
            boot::copy_field(&mut text, b"none")
        }
        let record = &state().record;
        let value = text.as_ptr() as u64;
        if !record.recorded {
            log(
                c"[pectin:boot] BSD root %s (PARTUUID=%s) selected by rd=\n",
                &[name as u64, value],
            );
        } else if valid && uuid == record.canonical {
            log(
                c"[pectin:boot] BSD root %s is the recorded startup partition PARTUUID=%s\n",
                &[name as u64, value],
            );
        } else {
            log(c"[pectin:boot] ERROR: BSD root %s (PARTUUID=%s) is not the recorded startup partition %s\n",&[name as u64,value,record.text.as_ptr() as u64]);
        }
        id
    }
}

fn property(entry: Object, key: &CStr, out: &mut [u8; 40]) -> bool {
    string(entry, key, |text| {
        for (i, byte) in out.iter_mut().enumerate() {
            // SAFETY: Only read through the terminator while the OSString
            // remains retained. A full non-terminated buffer is rejected.
            *byte = unsafe { text.cast::<u8>().add(i).read() };
            if *byte == 0 {
                return i != 0;
            }
        }
        false
    }) == Some(true)
}

fn below_root(volume: Object, id: u64) -> bool {
    // SAFETY: Each next parent is copied while its child is still retained.
    // The service plane is a permanent XNU global.
    unsafe {
        let mut parent = Retained::owned(kpi_IORegistryEntry_copyParentEntry(
            volume,
            kpi_gIOServicePlane,
        ));
        for _ in 0..8 {
            let Some(entry) = parent else { return false };
            if kpi_IORegistryEntry_getRegistryEntryID(entry.0) == id {
                return true;
            }
            parent = Retained::owned(kpi_IORegistryEntry_copyParentEntry(
                entry.0,
                kpi_gIOServicePlane,
            ));
        }
        false
    }
}

fn mounted(id: u64, text: &mut [u8; 37]) -> bool {
    // SAFETY: The visitor inspects only entries borrowed during iteration.
    // Both property copies must be nonempty and terminated before parsing.
    unsafe {
        let Some(dict) = Retained::owned(kpi_IOService_serviceMatching(
            c"AppleAPFSVolume".as_ptr(),
            ptr::null_mut(),
        )) else {
            return false;
        };
        find(dict, |entry| {
            let mut value = [0; 40];
            let mut uuid = [0; 16];
            if !property(entry, c"VolGroupMntFromName", &mut value)
                || !property(entry, c"VolGroupUUID", &mut value)
                || !below_root(entry, id)
                || kpi_uuid_parse(value.as_ptr().cast(), &raw mut uuid) != 0
                || uuid.iter().all(|&byte| byte == 0)
            {
                return false;
            }
            boot::format_uuid(&uuid, text);
            true
        })
    }
}

unsafe extern "C" fn worker(argument: Object) {
    let mut text = [0; 37];
    let mut tries = 0u32;
    // SAFETY: XNU supplied the opaque registry ID to this dedicated
    // IO thread. All strings remain live until the synchronous calls return.
    unsafe {
        while tries < 600 && !mounted(argument as u64, &mut text) {
            tries += 1;
            kpi_IOSleep(100);
        }
        if let Some(chosen) = (tries < 600).then(Retained::chosen).flatten() {
            if chosen.property(c"boot-uuid").is_some() {
                log(c"[pectin:boot] /chosen boot-uuid already set; kept\n", &[]);
            } else if let Some(data) =
                Retained::owned(kpi_OSData_withBytes(text.as_ptr().cast(), 37))
            {
                let ok = kpi_IORegistryEntry_setPropObj(chosen.0, c"boot-uuid".as_ptr(), data.0);
                let status = if ok { c"set" } else { c"NOT set" };
                log(
                    c"[pectin:boot] /chosen boot-uuid=%s (startup volume group) %s\n",
                    &[text.as_ptr() as u64, status.as_ptr() as u64],
                );
            }
        } else {
            log(
                c"[pectin:boot] no mounted volume group after %u ms; kern.bootuuid stays empty\n",
                &[u64::from(tries * 100)],
            );
        }
        kpi_IOExitThread();
    }
}

/// # Safety
/// Call after IOFindBSDRoot. Earlier publication could redirect startup.
pub unsafe fn publish_boot_uuid(id: u64) {
    // SAFETY: The thread receives only an integer registry ID and retains
    // no caller storage.
    unsafe {
        if id != 0 && kpi_IOCreateThread(worker, id as Object).is_null() {
            log(c"[pectin:boot] boot-uuid thread NOT started\n", &[]);
        }
    }
}
