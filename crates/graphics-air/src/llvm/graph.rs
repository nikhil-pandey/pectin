//! AIR graph storage from graphics/compiler/air2nir.c at 37a253b.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h}, compiler/shader_info.h
//! and util/hash_table.h. Copyright © 2014 Connor Abbott, © 2014-2015
//! Broadcom and © 2009,2012 Intel Corporation (Eric Anholt).
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
use super::{Handle, Value};
use core::ffi::{CStr, c_char, c_void};
use core::mem::{MaybeUninit, offset_of};
use core::ptr::{NonNull, null_mut};

// Mesa returns an initialized stack builder by value. Its cursor and flags
// contain padding. Only the compute workgroup dimensions need to be changed.
#[repr(C, align(8))]
struct ShaderPrefix {
    _info: [MaybeUninit<u8>; 376],
    workgroup: [u16; 3],
}

#[repr(C)]
struct State {
    _state: [MaybeUninit<u64>; 3],
    shader: *mut ShaderPrefix,
    implementation: Handle,
}

#[repr(C)]
struct HashEntry {
    _prefix: [MaybeUninit<u8>; 16],
    data: Handle,
}

#[repr(transparent)]
pub(crate) struct Table(Handle);

#[repr(C)]
pub(crate) struct Graph {
    builder: State,
    values: Table,
    blocks: Handle,
}

const _: () = {
    assert!(size_of::<ShaderPrefix>() == 384 && align_of::<ShaderPrefix>() == 8);
    assert!(offset_of!(ShaderPrefix, workgroup) == 376);
    assert!(size_of::<State>() == 40 && align_of::<State>() == 8);
    assert!(offset_of!(State, shader) == 24 && offset_of!(State, implementation) == 32);
    assert!(size_of::<HashEntry>() == 24 && align_of::<HashEntry>() == 8);
    assert!(offset_of!(HashEntry, data) == 16);
    assert!(size_of::<Graph>() == 56 && align_of::<Graph>() == 8);
    assert!(offset_of!(Graph, builder) == 0);
    assert!(offset_of!(Graph, values) == 40 && offset_of!(Graph, blocks) == 48);
};

// SAFETY: The native adapter checks the layouts and stage IDs. Hash tables
// retain pointer identities, never dereference keys and own ralloc children.
unsafe extern "C" {
    fn mf_nir_options(device: Handle) -> *const c_void;
    fn nir_builder_init_simple_shader(
        stage: i32,
        options: *const c_void,
        format: *const c_char,
        ...
    ) -> State;
    fn _mesa_pointer_hash_table_create(parent: Handle) -> Handle;
    fn _mesa_hash_table_destroy(
        table: Handle,
        delete: Option<unsafe extern "C" fn(*mut HashEntry)>,
    );
    fn _mesa_hash_table_search(table: Handle, key: Handle) -> *mut HashEntry;
    fn _mesa_hash_table_insert(table: Handle, key: Handle, data: Handle) -> *mut HashEntry;
    fn rzalloc_size(parent: Handle, bytes: usize) -> Handle;
    safe fn abort() -> !;
}

impl Table {
    /// # Safety
    /// Supply null for an independent table or a live translation context
    /// whose allocation arena outlives the table.
    pub(crate) unsafe fn new(graph: *mut Graph) -> Self {
        // SAFETY: The optional parent stays live until this table drops.
        unsafe {
            let parent = if graph.is_null() {
                null_mut()
            } else {
                (*graph).values.0
            };
            Self(_mesa_pointer_hash_table_create(parent))
        }
    }

    pub(crate) fn seen(&mut self, key: Handle, record: bool) -> bool {
        // SAFETY: This walk has exclusive access to its own visited set.
        unsafe {
            if !_mesa_hash_table_search(self.0, key).is_null() {
                return true;
            }
            if record {
                _mesa_hash_table_insert(self.0, key, key);
            }
        }
        false
    }
}

impl Drop for Table {
    fn drop(&mut self) {
        // SAFETY: The table is owned and drops before its optional parent.
        unsafe { _mesa_hash_table_destroy(self.0, None) };
    }
}

impl Graph {
    /// # Safety
    /// Supply a live device and a checked stage. The caller must release
    /// the shader separately when translation fails or the consumer is done.
    pub(super) unsafe fn new(device: Handle, name: &CStr, stage: i32, workgroup_x: u16) -> Self {
        // SAFETY: Mesa copies the name and returns a fresh builder. Only a
        // compute shader has an initial nonzero workgroup width.
        unsafe {
            let values = Table::new(null_mut());
            let builder = nir_builder_init_simple_shader(
                stage,
                mf_nir_options(device),
                c"%s".as_ptr(),
                name.as_ptr(),
            );
            if workgroup_x != 0 {
                (*builder.shader).workgroup = [workgroup_x, 1, 1];
            }
            Self {
                builder,
                values,
                blocks: null_mut(),
            }
        }
    }

    pub(super) fn shader(&self) -> Handle {
        self.builder.shader.cast()
    }

    pub(crate) fn cached(&self, value: Value<'_>) -> Handle {
        // SAFETY: A hit is read before any possible table mutation.
        unsafe {
            let entry = _mesa_hash_table_search(self.values.0, value.0);
            if entry.is_null() {
                null_mut()
            } else {
                (*entry).data
            }
        }
    }

    /// # Safety
    /// Supply the size of the translator's value record. All fields must
    /// accept zero and the record's alignment must fit Mesa's allocator.
    pub(crate) unsafe fn insert(&self, value: Value<'_>, bytes: usize) -> NonNull<c_void> {
        // SAFETY: The cache holds an individually allocated zeroed record
        // at a stable address until the arena drops. Fail before publication.
        unsafe {
            let Some(entry) = NonNull::new(rzalloc_size(self.values.0, bytes)) else {
                abort()
            };
            _mesa_hash_table_insert(self.values.0, value.0, entry.as_ptr());
            entry
        }
    }
}
