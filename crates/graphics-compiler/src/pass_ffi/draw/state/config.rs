//! Preserve the native fragment configuration and buffer slots for the
//! specialization workload, including unselected bytes of the configuration.

use super::State;
use crate::pass_ffi::Buffer;
use core::ffi::c_void;
use core::ptr;

pub(crate) struct ConfigState(State);

impl ConfigState {
    pub(crate) fn new(pipeline: *const c_void) -> Self {
        // SAFETY: The descriptor contains only numeric fields, nullable
        // pointers and optional storage, all of which accept zero bits.
        let mut state: State = unsafe { core::mem::zeroed() };
        state.pipeline = pipeline;
        Self(state)
    }

    pub(crate) fn raw(&self) -> *const c_void {
        ptr::from_ref(&self.0).cast()
    }

    pub(crate) fn configure(&mut self, size: u8, bytes: [u8; 4]) {
        self.0.fs_config_size = size;
        for (i, byte) in bytes.into_iter().enumerate() {
            self.0.fs_config[i].write(byte);
        }
    }

    pub(crate) fn values(&mut self, enabled: bool) {
        self.0.fs_values = enabled.into();
    }

    pub(crate) fn bind(&mut self, data: *const c_void, size: u32, inline: bool) {
        self.0.fs.buffers[2].write(if inline {
            Buffer {
                bytes: data,
                bytes_len: size,
                ..Buffer::default()
            }
        } else {
            Buffer {
                contents: data,
                size,
                ..Buffer::default()
            }
        });
    }
}
