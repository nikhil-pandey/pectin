//! Startup media selection from kernel/runtime/nvstore_ean.cpp at 7fc1ac74.
//! Resolve the same selector as IOFindBSDRoot. Every provider must be unique.
use super::{disk::Attachment, io::Io, log};
use core::ffi::{CStr, c_char, c_void};
use core::mem::offset_of;
use core::sync::atomic::{AtomicU32, Ordering};

type Object = *mut c_void;
type Failure = &'static CStr;
const CHAIN: Failure = c"startup media has an unexpected or ambiguous provider chain";

#[cfg(native_nvstore_host)]
use crate::nvstore_host::registry as sys;
#[cfg(not(native_nvstore_host))]
mod sys;

struct Retained(Object);

impl Drop for Retained {
    fn drop(&mut self) {
        // SAFETY: Each owned non-null registry object carries one reference.
        unsafe { sys::release_object(self.0) };
    }
}

impl Retained {
    fn owned(value: Object) -> Option<Self> {
        if value.is_null() {
            None
        } else {
            Some(Self(value))
        }
    }

    fn cast(&self, class: &CStr) -> Object {
        // SAFETY: Hold the object during the synchronous class check.
        unsafe { sys::cast(self.0, class.as_ptr()) }
    }

    fn property(&self, name: &CStr) -> Option<Self> {
        // SAFETY: The copied property arrives retained on success.
        Self::owned(unsafe { sys::property(self.0, name.as_ptr()) })
    }

    fn parent(&self, expected: Option<&CStr>) -> Result<Self, Failure> {
        // SAFETY: Hold the child and copied parent throughout the uniqueness
        // check. Both operations use the live IOService plane.
        unsafe {
            let plane = sys::plane();
            let parent = Self::owned(sys::parent(self.0, plane)).ok_or(CHAIN)?;
            if !sys::sole(self.0, parent.0, plane, true)
                || expected.is_some_and(|class| parent.cast(class).is_null())
            {
                return Err(CHAIN);
            }
            Ok(parent)
        }
    }

    fn uuid(&self) -> Option<[u8; 16]> {
        let property = self.property(c"UUID")?;
        let string = property.cast(c"OSString");
        if string.is_null() {
            return None;
        }
        let mut canonical = [0; 16];
        // SAFETY: The retained property owns the OSString's terminated
        // storage and the parser writes sixteen bytes on success.
        unsafe {
            let text = sys::string(string);
            if text.is_null() || sys::parse(text, canonical.as_mut_ptr()) != 0 {
                return None;
            }
        }
        if canonical == [0; 16] {
            return None;
        }
        // GPT stores its first three UUID fields in little-endian order.
        canonical[..4].reverse();
        canonical[4..6].reverse();
        canonical[6..8].reverse();
        Some(canonical)
    }

    fn lookup(&self) -> Result<Option<Self>, Failure> {
        // SAFETY: The dictionary and iterator stay live during enumeration.
        // Retain the sole match before releasing the iterator.
        unsafe {
            let Some(iterator) = Self::owned(sys::matching(self.0)) else {
                return Ok(None);
            };
            let collection = iterator.cast(c"OSCollectionIterator");
            if collection.is_null() {
                return Err(c"unexpected BSD media matching iterator");
            }
            let entry = sys::next(collection);
            if entry.is_null() {
                return Ok(None);
            }
            if !sys::next(collection).is_null() {
                return Err(c"ambiguous startup media match");
            }
            sys::retain(entry);
            Ok(Some(Self(entry)))
        }
    }
}

fn is_partition(name: &[u8]) -> bool {
    let Some(suffix) = name.strip_prefix(b"disk") else {
        return false;
    };
    let Some(separator) = suffix.iter().position(|&c| c == b's') else {
        return false;
    };
    let (unit, tail) = suffix.split_at(separator);
    let [b's', b'1'..=b'9', digits @ ..] = tail else {
        return false;
    };
    !unit.is_empty()
        && (unit.len() == 1 || !unit.starts_with(b"0"))
        && unit.iter().all(u8::is_ascii_digit)
        && digits.iter().all(u8::is_ascii_digit)
}

fn selector(label: &mut [u8; 128]) -> Result<Retained, Failure> {
    let name = label.as_mut_ptr().cast();
    // SAFETY: Both producers receive the entire writable label. The boot
    // device dictionary takes precedence over an explicit BSD name.
    unsafe {
        if let Some(dict) = Retained::owned(sys::root_matching(name, label.len())) {
            return Ok(dict);
        }
        if sys::read_arg(c"rd".as_ptr(), name.cast(), label.len() as i32) == 0
            || label[127] != 0
            || !CStr::from_bytes_until_nul(label).is_ok_and(|s| is_partition(s.to_bytes()))
        {
            return Err(c"startup selector is not a complete disk partition name");
        }
    }
    {
        // SAFETY: The path is static and the chosen node is returned owned.
        let chosen = Retained::owned(unsafe { sys::chosen(c"/chosen".as_ptr()) })
            .ok_or(c"startup device tree is unavailable")?;
        let matching = chosen.property(c"root-matching");
        let boot_uuid = chosen.property(c"boot-uuid");
        let overridden = matching.is_some() || boot_uuid.is_some();
        drop(matching);
        drop(boot_uuid);
        if overridden {
            return Err(c"device tree overrides the explicit startup partition");
        }
    }
    // SAFETY: The validated name has a terminator inside the live label.
    Retained::owned(unsafe { sys::bsd(name) }).ok_or(c"could not build BSD startup media match")
}

fn wait_for_media(dict: Retained, mode: &AtomicU32, deadline: u64) -> Result<Retained, Failure> {
    while mode.load(Ordering::Acquire) == 0 && sys::now_us() < deadline {
        if let Some(media) = dict.lookup()? {
            return Ok(media);
        }
        sys::delay(20);
    }
    Err(c"startup media was not published in time")
}

#[repr(C)]
struct Probe {
    disk: Attachment,
    name: *const c_char,
    first: u64,
    last: u64,
}

const _: () = {
    assert!(size_of::<Probe>() == 64 && align_of::<Probe>() == 8);
    assert!(offset_of!(Probe, disk) == 0 && offset_of!(Probe, name) == 40);
    assert!(offset_of!(Probe, first) == 48 && offset_of!(Probe, last) == 56);
};

impl Probe {
    fn resolve(&mut self, media: Retained) -> Result<(u64, [u8; 16]), Failure> {
        if media.cast(c"IOMedia").is_null() {
            return Err(c"startup match is not IOMedia");
        }
        // SAFETY: The entry stays retained through both identity queries.
        let id = unsafe { sys::entry_id(media.0) };
        let uuid = media.uuid().ok_or(c"startup media has no valid GPT UUID")?;
        let scheme = media.parent(Some(c"IOGUIDPartitionScheme"))?;
        drop(media);
        let whole = scheme.parent(Some(c"IOMedia"))?;
        drop(scheme);
        let driver = whole.parent(Some(c"IOBlockStorageDriver"))?;
        let unavailable = c"no live startup storage provider";
        let provider = driver.parent(None).map_err(|_| unavailable)?;
        // SAFETY: All three retained objects outlive the provider lookup.
        // The sole probe owns the zeroed disk record and no transfer has begun.
        let name = unsafe { self.disk.select(provider.0, driver.0, whole.0) };
        drop(provider);
        drop(whole);
        drop(driver);
        self.name = name.ok_or(unavailable)?.as_ptr();
        Ok((id, uuid))
    }

    fn discover(
        &mut self,
        io: &Io,
        mode: &AtomicU32,
        deadline: u64,
        id: &mut u64,
        root: &mut [u8; 64],
    ) -> Result<(), Failure> {
        let mut label = [0; 128];
        let media = wait_for_media(selector(&mut label)?, mode, deadline)?;
        let (media_id, uuid) = self.resolve(media)?;
        *id = media_id;
        crate::identity::copy_field(&mut root[..63], &label[..63]);
        root[63] = 0;
        // SAFETY: The selector supplies a terminated name, the bus label is
        // static and the attachment generation is a single unsigned word.
        unsafe {
            log(
                c"[pectin:nv] matched startup IOMedia %s to %s attachment %u\n",
                &[
                    label.as_ptr() as u64,
                    self.name as u64,
                    self.disk.reference.generation.into(),
                ],
            );
        }
        self.disk
            .partition(io, &uuid, &mut self.first, &mut self.last)
    }
}

/// # Safety
/// Only the sole probe may call this entry point. The mode word is accessed
/// atomically. Keep the IO table stable and the initialized outputs disjoint
/// and unpublished through return. The service publishes them under its lock.
// SAFETY: The native caller owns the stack record and root outputs until publication.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_keystore_probe(
    io: &Io,
    mode: &AtomicU32,
    deadline: u64,
    probe: &mut Probe,
    id: &mut u64,
    root: &mut [u8; 64],
) -> *const c_char {
    probe
        .discover(io, mode, deadline, id, root)
        .err()
        .map_or(core::ptr::null(), CStr::as_ptr)
}
