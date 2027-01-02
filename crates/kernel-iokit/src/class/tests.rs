//! OSMetaClass allocation and constructor checks from tests/drivers/kpi.cpp
//! at 10f145cd. Both injected operations are ordinary Rust functions.
use super::{Definition, MetaClass, initialize};
use core::ffi::{CStr, c_void};
use core::ptr;

fn factory(_: *const c_void) -> *mut c_void {
    ptr::null_mut()
}

#[test]
fn metaclass_construction() {
    let mut original = [0u64; 32];
    original[..3].copy_from_slice(&[7, 42, 33]);
    let mut copy = [0u64; 32];
    let mut class = MetaClass {
        storage: [0; 64],
        methods: ptr::null_mut(),
    };
    let mut constructed = 0;

    for fail in [true, false] {
        let definition = Definition {
            name: c"Device".as_ptr(),
            parent: ptr::null(),
            bytes: 256,
            factory: factory as *const () as u64,
        };
        // SAFETY: Both complete, disjoint tables and the aligned object
        // outlive the callbacks. The mock constructor installs the original
        // address point into the first word of the 64-byte object.
        let success = unsafe {
            initialize(
                &mut class,
                original.as_ptr(),
                definition,
                |bytes| {
                    assert_eq!(bytes, size_of_val(&copy));
                    if fail {
                        ptr::null_mut()
                    } else {
                        copy.as_mut_ptr().cast()
                    }
                },
                |object, name, parent, bytes| {
                    assert!(parent.is_null());
                    assert_eq!(CStr::from_ptr(name), c"Device");
                    assert_eq!(bytes, 256);
                    assert_eq!(*object.cast::<[u8; 64]>(), [0; 64]);
                    object.cast::<*const u64>().write(original.as_ptr().add(2));
                    constructed += 1;
                },
            )
        };
        assert_eq!(success, !fail);
        assert_eq!(constructed, usize::from(!fail));
    }
    assert_eq!(class.methods, copy.as_mut_ptr().wrapping_add(2));
    assert_eq!(&class.storage[..8], &(class.methods as usize).to_ne_bytes());
    for (i, word) in copy.iter().enumerate() {
        if i == 21 + 2 {
            assert_eq!(*word, factory as *const () as u64);
            assert_eq!(original[i], 0);
        } else {
            assert_eq!(*word, original[i]);
        }
    }
}
