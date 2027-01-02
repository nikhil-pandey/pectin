//! Borrow the translator's value cache and save Mesa cursors. The cache
//! owns each zero-initialized record separately, so insertion never moves
//! an earlier record. No record reference spans a recursive lookup.

use super::{Builder, Def, Local, LocalType, Pred, memory};
use super::{interface::Info, texture::Operand};
use crate::air2nir::{
    constants::{self, Binding},
    flow::PhiList,
    pointer::{
        lower::Address,
        offset::{self, ResourceError},
    },
};
use crate::llvm::pointer::{Pointer, PrivateVariable};
use crate::llvm::{
    Value,
    ir::{Instruction, constants::Global, gep, opcode},
};
use crate::storage::{Diagnostic, Storage};
use core::ffi::{CStr, c_char, c_void};
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::{NonNull, null_mut};

pub(crate) const MEMBERS: usize = 24;
type Ptr = *mut c_void;

#[derive(Clone, Copy)]
#[repr(C)]
struct Record<'a> {
    kind: u32,
    def: Def<'a>,
    members: [Ptr; MEMBERS],
    count: u32,
    resource: u32,
    offset: Def<'a>,
    nonnull: Pred<'a>,
    private: PrivateVariable,
    candidates: u64,
    which: Def<'a>,
}

#[derive(Clone, Copy)]
#[repr(transparent)]
pub(crate) struct Entry<'a>(NonNull<Record<'a>>);

pub(crate) struct Values<'a> {
    graph: Ptr,
    pub(crate) b: Builder<'a>,
    layout: Ptr,
    pub(crate) phi_storage: &'a Storage,
    pub(crate) phis: PhiList<'a>,
    pub(crate) aggregate_phis: PhiList<'a>,
    info: &'a mut Info,
    error: Option<Diagnostic<'a>>,
    private: bool,
    pub(crate) int64: bool,
    pub(super) base: Option<Def<'a>>,
    pub(super) size: Option<Def<'a>>,
}

const _: () = {
    type Raw = Record<'static>;
    assert!(size_of::<Option<Entry<'static>>>() == 8);
    assert!(size_of::<Raw>() == 256 && align_of::<Raw>() == 8);
    assert!(offset_of!(Raw, kind) == 0 && offset_of!(Raw, def) == 8);
    assert!(offset_of!(Raw, members) == 16 && offset_of!(Raw, count) == 208);
    assert!(offset_of!(Raw, resource) == 212 && offset_of!(Raw, offset) == 216);
    assert!(offset_of!(Raw, nonnull) == 224 && offset_of!(Raw, private) == 232);
    assert!(offset_of!(Raw, candidates) == 240 && offset_of!(Raw, which) == 248);
};

// Mesa alone interprets the cursor, including its possible padding.
type Cursor = MaybeUninit<[u64; 2]>;

// SAFETY: The air_entry_abi.c adapters use the same shader and module throughout
// each lookup. Only the translator owns the cache, and Mesa owns the shader.
unsafe extern "C" {
    fn pectin_air_phi_local<'a>(
        b: Builder<'a>,
        width: u32,
        kind: LocalType,
        name: *const c_char,
    ) -> Local<'a>;
    fn pectin_air_cached<'a>(graph: Ptr, v: Value<'a>) -> Option<Entry<'a>>;
    fn pectin_air_insert<'a>(graph: Ptr, v: Value<'a>, size: usize) -> Entry<'a>;
    fn pectin_air_base_constant<'a>(b: Builder<'a>) -> Def<'a>;
    fn pectin_air_set_base(value: Def<'_>, base: u32);
    fn pectin_air_private_array(b: Builder<'_>, words: u32, name: *const c_char)
    -> PrivateVariable;
    fn pectin_air_store_constant(b: Builder<'_>, var: PrivateVariable, index: u32, word: u32);
    fn pectin_air_constant_cursor(b: Builder<'_>, after: Ptr, saved: *mut Cursor);
    fn pectin_nir_restore_cursor(b: Builder<'_>, saved: *const Cursor);
}

impl<'a> Builder<'a> {
    pub(crate) fn at_constant<T>(self, after: Option<Def<'a>>, emit: impl FnOnce() -> T) -> T {
        let mut saved = Cursor::uninit();
        // SAFETY: A base definition belongs to this implementation. A null
        // base selects the top of the entry block, dominating every use.
        unsafe { pectin_air_constant_cursor(self, after.map_or(null_mut(), |d| d.0), &mut saved) };
        let value = emit();
        // SAFETY: Emission only inserts instructions. The original cursor is
        // still live and is restored even if the operation returned an error.
        unsafe { pectin_nir_restore_cursor(self, &saved) };
        value
    }
}

impl<'a> Values<'a> {
    /// # Safety
    /// The exclusive graph starts with its initialized Mesa builder. The
    /// graph, LLVM layout and input module must stay live for this borrow.
    pub(crate) unsafe fn new(
        graph: Ptr,
        layout: Ptr,
        info: &'a mut Info,
        error: Diagnostic<'a>,
        phi_storage: &'a Storage,
    ) -> Self {
        Self {
            graph,
            b: Builder(graph, core::marker::PhantomData),
            layout,
            phi_storage,
            phis: PhiList::default(),
            aggregate_phis: PhiList::default(),
            info,
            error: Some(error),
            private: false,
            int64: false,
            base: None,
            size: None,
        }
    }

    pub(crate) fn failed(&self) -> bool {
        self.error.is_none()
    }

    pub(crate) fn error(&mut self) -> Diagnostic<'_> {
        self.error.take().unwrap_or_default()
    }

    pub(crate) fn phi_local(
        &self,
        width: u32,
        kind: LocalType,
        name: &'static CStr,
    ) -> Option<Local<'a>> {
        if !(1..=16).contains(&width) {
            return None;
        }
        // SAFETY: The type is a checked GLSL discriminant. Mesa rejects
        // unsupported vector widths before creating a shader-owned local.
        unsafe { pectin_air_phi_local(self.b, width, kind, name.as_ptr()) }.optional()
    }

    pub(crate) fn cached(&self, v: Value<'a>) -> Option<Entry<'a>> {
        // SAFETY: A hit belongs to this shader and stays live through emission.
        unsafe { pectin_air_cached(self.graph, v) }
    }

    pub(crate) fn create(&mut self, v: Value<'a>, kind: u32) -> Entry<'a> {
        // SAFETY: The adapter aborts on allocation failure. The arena
        // aligns each record to at least eight bytes. All fields accept
        // zero and no lookup precedes initialization of kind.
        let entry = unsafe { pectin_air_insert(self.graph, v, size_of::<Record>()) };
        self.edit(entry).kind = kind;
        entry
    }

    fn read(&self, entry: Entry<'a>) -> &Record<'a> {
        // SAFETY: The handle is tied to this live cache. A mutation requires
        // exclusive access to Values and cannot overlap this borrow.
        unsafe { entry.0.as_ref() }
    }

    fn edit(&mut self, mut entry: Entry<'a>) -> &mut Record<'a> {
        // SAFETY: The caller exclusively borrows this cache through Values.
        unsafe { entry.0.as_mut() }
    }

    pub(crate) fn kind(&self, entry: Entry<'a>) -> u32 {
        self.read(entry).kind
    }

    pub(crate) fn definition(&self, entry: Entry<'a>) -> Option<Def<'a>> {
        let def = self.read(entry).def;
        (!def.0.is_null()).then_some(def)
    }

    pub(crate) fn offset(&self, entry: Entry<'a>) -> Option<Def<'a>> {
        let offset = self.read(entry).offset;
        (!offset.0.is_null()).then_some(offset)
    }

    pub(crate) fn set_definition(&mut self, entry: Entry<'a>, def: Def<'a>) {
        self.edit(entry).def = def;
    }

    pub(crate) fn count(&self, entry: Entry<'a>) -> u32 {
        self.read(entry).count
    }

    pub(crate) fn copy_members(&mut self, entry: Entry<'a>, source: Entry<'a>) {
        self.edit(entry).members = self.read(source).members;
    }

    pub(crate) fn set_nonnull(&mut self, entry: Entry<'a>, nonnull: Pred<'a>) {
        self.edit(entry).nonnull = nonnull;
    }

    pub(crate) fn set_count(&mut self, entry: Entry<'a>, count: u32) {
        self.edit(entry).count = count;
    }

    pub(crate) fn member(&self, entry: Entry<'a>, index: usize) -> Option<Def<'a>> {
        let def = *self.read(entry).members.get(index)?;
        (!def.is_null()).then_some(Def(def, core::marker::PhantomData))
    }

    pub(crate) fn set_member(&mut self, entry: Entry<'a>, index: u32, def: Option<Def<'a>>) {
        self.edit(entry).members[index as usize] = def.map_or(null_mut(), |d| d.0);
    }

    pub(crate) fn set_resource(&mut self, entry: Entry<'a>, resource: u32) {
        self.edit(entry).resource = resource;
    }

    pub(crate) fn copy_value(&mut self, v: Value<'a>, source: Entry<'a>) {
        // The private arrays and all NIR definitions have shader lifetime.
        let record = *self.read(source);
        let entry = self.create(v, record.kind);
        *self.edit(entry) = record;
    }

    pub(crate) fn create_address(&mut self, v: Value<'a>, root: Pointer) -> Entry<'a> {
        let entry = self.create(v, root.kind);
        let record = self.edit(entry);
        record.resource = root.resource;
        record.private = root.private;
        record.candidates = root.candidates;
        entry
    }

    pub(crate) fn publish_address(&mut self, v: Value<'a>, address: Address<'a>) {
        let entry = self.create_address(v, address.root);
        let record = self.edit(entry);
        record.which = address.which.unwrap_or(Def(null_mut(), PhantomData));
        record.offset = address.offset.unwrap_or(Def(null_mut(), PhantomData));
        record.nonnull = address.nonnull.unwrap_or(Pred(null_mut(), PhantomData));
    }

    pub(crate) fn copy_base(&mut self, entry: Entry<'a>, base: Entry<'a>) {
        let source = self.read(base);
        let (resource, private, nonnull, candidates, which) = (
            source.resource,
            source.private,
            source.nonnull,
            source.candidates,
            source.which,
        );
        let record = self.edit(entry);
        record.resource = resource;
        record.private = private;
        record.nonnull = nonnull;
        record.candidates = candidates;
        record.which = which;
    }

    pub(crate) fn set_offset(&mut self, entry: Entry<'a>, offset: Def<'a>) {
        self.edit(entry).offset = offset;
    }

    pub(crate) fn set_which(&mut self, entry: Entry<'a>, which: Def<'a>) {
        self.edit(entry).which = which;
    }

    pub(crate) fn info(&mut self) -> &mut Info {
        self.info
    }

    pub(crate) fn private_arrays(&self) -> bool {
        self.private
    }

    pub(crate) fn imageblock_base(&mut self) {
        // SAFETY: This shader owns the new constant until lowering.
        self.base = Some(unsafe { pectin_air_base_constant(self.b) });
    }

    pub(crate) fn imageblock_size(&mut self, size: Def<'a>) {
        self.size = Some(size);
    }

    pub(crate) fn patch_imageblock(&self, offset: u32) {
        if let Some(base) = self.base {
            // SAFETY: Only the base creator above supplies this scalar
            // constant. Patching precedes passes that replace definitions.
            unsafe { pectin_air_set_base(base, offset) };
        }
    }

    pub(crate) fn allocated_size(&self, inst: Instruction<'a>) -> u64 {
        // SAFETY: The target data belongs to the current instruction's module.
        unsafe { inst.allocated_size(self.layout) }
    }

    pub(crate) fn allocate_private(&mut self, v: Value<'a>, words: u32) {
        assert!((1..=4096).contains(&words));
        // SAFETY: The implementation owns this nonempty, bounded uint array
        // until translation and all its private accesses are complete.
        let private = unsafe { pectin_air_private_array(self.b, words, c"priv".as_ptr()) };
        let kind = crate::air2nir::pointer::PRIVATE;
        let entry = self.create(v, kind);
        self.edit(entry).private = private;
        self.set_offset(entry, self.b.imm_int(0));
        self.mark_private();
    }

    pub(crate) fn mark_private(&mut self) {
        self.private = true;
    }

    pub(crate) fn resource_slot(
        &mut self,
        entry: Entry<'a>,
        sampler: bool,
    ) -> Result<u32, ResourceError> {
        let address = self.address(entry);
        let info = self.info();
        let mask = if sampler {
            &mut info.sampler_mask
        } else {
            &mut info.texture_mask
        };
        offset::resource_slot(
            address,
            sampler,
            &mut info.arg_resources,
            &mut info.arg_resource_count,
            mask,
        )
    }

    pub(crate) fn mark_access(&mut self, write: bool) {
        if write {
            self.info().writes_addresses = true;
        } else {
            self.info().reads_addresses = true;
        }
    }

    pub(crate) fn binding<'s>(&mut self, v: Value<'a>, storage: &'s Storage) -> Binding<'s> {
        assert!(v.is_global());
        // SAFETY: The call borrows the module's target layout and exclusively
        // lends the two disjoint initialized sampler fields. Binding cannot
        // reenter the cache and retains only the caller's temporary storage.
        let global = unsafe { Global::borrow(v, self.layout) };
        let b = self.b;
        let info = self.info();
        constants::bind(
            global,
            storage,
            b.compute(),
            b.shared_size(),
            &mut info.inline_sampler_bits,
            &mut info.inline_sampler_count,
        )
    }

    pub(crate) fn publish_global(
        &mut self,
        v: Value<'a>,
        kind: u32,
        slot: u32,
        offset: Option<u32>,
        table: Option<&[u8]>,
    ) -> Entry<'a> {
        let private = table.map_or(PrivateVariable::default(), |bytes| {
            assert!((4..=16384).contains(&bytes.len()) && bytes.len().is_multiple_of(4));
            let (words, _) = bytes.as_chunks::<4>();
            // SAFETY: A nonempty, bounded uint array in this implementation.
            let var =
                unsafe { pectin_air_private_array(self.b, words.len() as u32, c"ctab".as_ptr()) };
            for (index, &word) in words.iter().enumerate() {
                // SAFETY: The shader owns the local and the index is below
                // its length. The scalar has the same bytes as a C memcpy.
                unsafe {
                    pectin_air_store_constant(self.b, var, index as u32, u32::from_ne_bytes(word))
                };
            }
            var
        });
        let offset = offset.map(|n| self.b.imm_int(n as i32));
        let entry = self.create(v, kind);
        let record = self.edit(entry);
        record.resource = slot;
        if let Some(offset) = offset {
            record.offset = offset;
        }
        record.private = private;
        assert!(slot < 32);
        entry
    }

    pub(super) fn resource(&mut self, value: Value<'a>) -> Operand<'a> {
        let Some(entry) = self.get(value) else {
            return Operand {
                def: Def(null_mut(), core::marker::PhantomData),
                kind: 0,
                slot: 0,
            };
        };
        let record = self.read(entry);
        Operand {
            def: if record.kind == 4 {
                record.offset
            } else {
                record.nonnull.def()
            },
            kind: record.kind,
            slot: record.resource,
        }
    }

    pub(super) fn memory(
        &mut self,
        value: Value<'a>,
    ) -> Option<crate::air2nir::pointer::memory::Memory<'a>> {
        let entry = self.get(value)?;
        Some(self.memory_entry(entry))
    }

    pub(crate) fn memory_entry(
        &self,
        entry: Entry<'a>,
    ) -> crate::air2nir::pointer::memory::Memory<'a> {
        // SAFETY: The private array, if present, is owned by this shader's
        // implementation and stays live through all uses of the address.
        unsafe { memory::decode(self.address(entry)) }
    }

    pub(crate) fn address(&self, entry: Entry<'a>) -> Address<'a> {
        let record = self.read(entry);
        Address {
            root: Pointer {
                kind: record.kind,
                resource: record.resource,
                private: record.private,
                candidates: record.candidates,
                nullable: !record.nonnull.0.is_null(),
            },
            offset: (!record.offset.0.is_null()).then_some(record.offset),
            nonnull: (!record.nonnull.0.is_null()).then_some(record.nonnull),
            which: (!record.which.0.is_null()).then_some(record.which),
        }
    }

    pub(crate) fn indices(
        &self,
        v: Value<'a>,
    ) -> impl Iterator<Item = Option<gep::Index<'a>>> + use<'a> {
        assert!(
            v.instruction()
                .is_some_and(|i| i.opcode() == opcode::GET_ELEMENT_PTR)
                || v.pointer_expression()
                    .is_some_and(|(_, op)| op == opcode::GET_ELEMENT_PTR)
        );
        // SAFETY: The GEP and target data belong to the same immutable module.
        // Resolving its indices can emit NIR but cannot edit either LLVM input.
        unsafe { gep::indices(v, self.layout) }
    }
}
