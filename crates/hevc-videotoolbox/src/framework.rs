//! Resolve the SDK exports only after dyld announces VideoToolbox. Linking
//! them at load time would bring the media frameworks into every Metal client.
#![allow(
    unsafe_code,
    reason = "system dlsym and typed framework function addresses"
)]

use core::ffi::{CStr, c_char, c_void};

// SAFETY: dlfcn.h returns an untyped address on Darwin and Linux.
unsafe extern "C" {
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
}

pub(crate) fn symbol(name: &CStr) -> Option<*mut c_void> {
    #[cfg(target_vendor = "apple")]
    let default = (-2_isize) as *mut c_void;
    #[cfg(not(target_vendor = "apple"))]
    let default = core::ptr::null_mut();
    // SAFETY: RTLD_DEFAULT searches the process for this terminated name.
    let address = unsafe { dlsym(default, name.as_ptr()) };
    (!address.is_null()).then_some(address)
}

// Keep the dlsym spelling beside its SDK prototype. Non-functions include
// addresses of CFStringRef globals and the software decoder's recursion key.
macro_rules! framework {
    ($($name:ident($($arg:ty),*) $(-> $result:ty)?;)+
     { $($field:ident: $ty:ty = $value:expr;)+ }) => {
        #[allow(non_snake_case)]
        struct Api {
            $(
                #[cfg(not(native_software_test))]
                $name: unsafe extern "C" fn($($arg),*) $(-> $result)?,
                #[cfg(native_software_test)]
                $name: unsafe fn($($arg),*) $(-> $result)?,
            )+
            $($field: $ty,)+
        }

        impl Api {
            fn load() -> Option<Self> {
                Some(Self {
                    $($name: {
                        let name = const {
                            let bytes = concat!(stringify!($name), "\0").as_bytes();
                            match core::ffi::CStr::from_bytes_with_nul(bytes) {
                                Ok(name) => name,
                                Err(_) => panic!("invalid VideoToolbox symbol"),
                            }
                        };
                        let address = $crate::framework::symbol(name)?;
                        // Check the real process lookup, then use the typed
                        // Rust function directly in the software workload.
                        #[cfg(native_software_test)]
                        {
                            assert_eq!(address, mock::$name as *mut core::ffi::c_void, "{name:?}");
                            mock::$name
                        }
                        #[cfg(not(native_software_test))]
                        // SAFETY: The named system export has this C signature.
                        // The frameworks stay loaded while the provider is registered.
                        unsafe { core::mem::transmute::<*mut core::ffi::c_void, unsafe extern "C" fn($($arg),*) $(-> $result)?>(address) }
                    },)+
                    $($field: $value,)+
                })
            }
        }
    };
}
pub(crate) use framework;
