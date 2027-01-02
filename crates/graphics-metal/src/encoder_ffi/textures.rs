//! Render encoder texture ownership. The manually reference-counted encoder
//! lends its slots for one selector and releases all three arrays at teardown.
use crate::encoder;
use crate::objc::{self, Object};
use core::mem::offset_of;
use core::ptr::null_mut;

const VERTEX: usize = 16;
const FRAGMENT: usize = 32;
const INDIRECT: usize = 32;

#[repr(C)]
struct Textures {
    fragment: [Object; FRAGMENT],
    vertex: [Object; VERTEX],
    indirect: [Object; INDIRECT],
    indirect_count: u32,
    fragment_mask: u32,
}

const _: () = {
    assert!(size_of::<Textures>() == 648 && align_of::<Textures>() == 8);
    assert!(offset_of!(Textures, fragment) == 0);
    assert!(offset_of!(Textures, vertex) == 256);
    assert!(offset_of!(Textures, indirect) == 384);
    assert!(offset_of!(Textures, indirect_count) == 640);
    assert!(offset_of!(Textures, fragment_mask) == 644);
};

/// # Safety
/// The array must be null or contain a live object or nil at index.
unsafe fn texture(objects: *const Object, index: usize) -> Object {
    if objects.is_null() {
        return null_mut();
    }
    // SAFETY: The caller checked the range before any access to this element.
    let object = unsafe { objects.add(index).read() };
    // SAFETY: The owner keeps the object alive through the selector.
    if unsafe { objc::is_class(object, c"PectinV3DTexture") } {
        object
    } else {
        null_mut()
    }
}

/// # Safety
/// Lend the encoder's initialized texture slots for one binding. The input
/// array must be null or readable through the clipped range. Keep each
/// object alive until the encoder acquires its own reference.
// SAFETY: native/encoder.h checks the stage values and both slot arrays.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_set_textures(
    set: *mut Textures,
    stage: u32,
    first: usize,
    count: usize,
    textures: *const Object,
) {
    let fragment = stage == 1;
    let limit = if fragment { FRAGMENT } else { VERTEX };
    let count = encoder::texture_count(first, count, limit);
    if count == 0 {
        return;
    }
    // SAFETY: The selected array has exactly limit slots. Raw pointers keep
    // all borrows short across retain and release, which can invoke dealloc.
    let slots: *mut Object = unsafe {
        if fragment {
            (&raw mut (*set).fragment).cast()
        } else {
            (&raw mut (*set).vertex).cast()
        }
    };
    for i in 0..count {
        let index = first + i;
        // SAFETY: Clipping bounds both the input and the destination.
        let (next, slot) = unsafe { (texture(textures, i), slots.add(index)) };
        // SAFETY: The initialized slot holds nil or one owned reference.
        let old = unsafe { slot.read() };
        if next == old {
            continue;
        }
        // SAFETY: The new object is still live. Publish its retained value
        // and the corresponding mask before dropping the old reference.
        unsafe {
            slot.write(objc::retain(next));
            if fragment {
                let bit = 1u32 << index;
                if next.is_null() {
                    (*set).fragment_mask &= !bit;
                } else {
                    (*set).fragment_mask |= bit;
                }
            }
            objc::release(old);
        }
    }
}

/// # Safety
/// Lend the initialized encoder slots and a null or readable array of
/// count objects. Keep every supplied object live through the call.
// SAFETY: native/encoder.h checks the ordered indirect set layout.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_use_textures(
    set: *mut Textures,
    resources: *const Object,
    count: usize,
) {
    if resources.is_null() {
        return;
    }
    for i in 0..count {
        // SAFETY: Only this selector may add entries during the call.
        let used = unsafe { (*set).indirect_count as usize };
        if used >= INDIRECT {
            break;
        }
        // SAFETY: i is within the caller's live array.
        let candidate = unsafe { texture(resources, i) };
        // SAFETY: Only the prefix of retained entries participates in lookup.
        if candidate.is_null() || unsafe { (&(*set).indirect)[..used].contains(&candidate) } {
            continue;
        }
        // SAFETY: Keep the first occurrence of each texture. There is room
        // for one more owned reference and no borrow spans the retain.
        unsafe {
            let retained = objc::retain(candidate);
            let index = (*set).indirect_count as usize;
            (*set).indirect_count += 1;
            (*set).indirect[index] = retained;
        }
    }
}

/// # Safety
/// Call exactly once at teardown, after the final use of all slots.
// SAFETY: native/encoder.h declares the encoder dealloc entry.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_release_textures(set: *const Textures) {
    // SAFETY: Each populated entry owns one reference. libobjc accepts nil.
    // Preserve vertex, fragment and indirect release order.
    unsafe {
        for i in 0..VERTEX {
            objc::release((*set).vertex[i]);
        }
        for i in 0..FRAGMENT {
            objc::release((*set).fragment[i]);
        }
        for i in 0..(*set).indirect_count as usize {
            objc::release((*set).indirect[i]);
        }
    }
}
