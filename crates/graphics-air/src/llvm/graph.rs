//! AIR graph storage from graphics/compiler/air2nir.c at 37a253b.
//! Mesa 26.3.2 src/util/hash_table.h. Copyright © 2009,2012 Intel Corporation
//! (Eric Anholt). SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
use super::{Handle, Value};
use crate::nir::Def;
use core::cell::Cell;
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::{NonNull, null_mut};

#[repr(C)]
struct HashEntry {
    _prefix: [MaybeUninit<u8>; 16],
    data: Handle,
}

pub(crate) struct Table(Handle);

pub(crate) struct Cache {
    values: Table,
    blocks: Cell<Handle>,
}

struct MappedBlock {
    block: Handle,
    end_marker: Handle,
}

const _: () = {
    assert!(size_of::<HashEntry>() == 24 && align_of::<HashEntry>() == 8);
    assert!(offset_of!(HashEntry, data) == 16);
};

// SAFETY: air_math_abi.c checks the entry layout. Mesa pointer tables
// retain identities, never dereference keys and own ralloc children.
unsafe extern "C" {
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

// Mesa accepts null at destruction but requires a live table at lookup
// and insertion. A failed allocation must never reach either operation.
fn checked(table: Handle) -> Handle {
    if table.is_null() {
        abort();
    }
    table
}

impl Table {
    /// # Safety
    /// The optional cache must outlive the returned table.
    pub(crate) unsafe fn new(cache: Option<&Cache>) -> Self {
        let parent = cache.map_or(null_mut(), |cache| cache.values.0);
        // SAFETY: The optional parent stays live until this table drops.
        Self(unsafe { _mesa_pointer_hash_table_create(parent) })
    }

    pub(crate) fn seen(&mut self, key: Handle, record: bool) -> bool {
        // SAFETY: This walk has exclusive access to its own visited set.
        unsafe {
            if !_mesa_hash_table_search(checked(self.0), key).is_null() {
                return true;
            }
            if record {
                _mesa_hash_table_insert(checked(self.0), key, key);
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

impl Cache {
    pub(super) fn new() -> Self {
        Self {
            // SAFETY: This root table owns its entire arena.
            values: unsafe { Table::new(None) },
            blocks: Cell::new(null_mut()),
        }
    }

    pub(crate) fn cached(&self, value: Value<'_>) -> Handle {
        // SAFETY: A hit is read before any possible table mutation.
        unsafe {
            let entry = _mesa_hash_table_search(checked(self.values.0), value.0);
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
            _mesa_hash_table_insert(checked(self.values.0), value.0, entry.as_ptr());
            entry
        }
    }
}

impl Cache {
    pub(super) fn init_blocks(&self) {
        // SAFETY: The value table owns this child through the whole emission.
        self.blocks
            .set(unsafe { _mesa_pointer_hash_table_create(self.values.0) });
    }

    pub(super) fn map_block(&self, source: Handle, block: Handle) {
        // SAFETY: The arena aligns pointer-sized records. The target is a
        // shader block. Its marker remains absent until its terminator.
        unsafe {
            let entry = rzalloc_size(self.values.0, size_of::<MappedBlock>()).cast::<MappedBlock>();
            if entry.is_null() {
                abort();
            }
            entry.write(MappedBlock {
                block,
                end_marker: null_mut(),
            });
            _mesa_hash_table_insert(checked(self.blocks.get()), source, entry.cast());
        }
    }

    fn mapped(&self, source: Handle) -> Option<NonNull<MappedBlock>> {
        // SAFETY: The block table only contains stable MappedBlock allocations.
        // The returned pointer stays private to this cache.
        unsafe {
            let entry = _mesa_hash_table_search(checked(self.blocks.get()), source);
            if entry.is_null() {
                None
            } else {
                NonNull::new((*entry).data.cast())
            }
        }
    }

    pub(crate) fn same_block(&self, source: Handle, value: Def<'_>) -> bool {
        self.mapped(source).is_some_and(|entry| {
            // SAFETY: The shader and the mapped block are still live.
            unsafe { entry.as_ref().block == value.block() }
        })
    }

    pub(super) fn target(&self, source: Handle) -> Handle {
        let entry = self.mapped(source).unwrap_or_else(|| abort());
        // SAFETY: The target is initialized before emission begins.
        unsafe { entry.as_ref().block }
    }

    pub(super) fn set_marker(&self, source: Handle, marker: Handle) {
        let mut entry = self.mapped(source).unwrap_or_else(|| abort());
        // SAFETY: No reference to this entry survives another cache operation.
        unsafe { entry.as_mut().end_marker = marker };
    }

    pub(super) fn marker(&self, source: Handle) -> Option<Handle> {
        let entry = self.mapped(source)?;
        // SAFETY: A live block either has no marker or a shader-owned nop.
        let marker = unsafe { entry.as_ref().end_marker };
        (!marker.is_null()).then_some(marker)
    }
}
