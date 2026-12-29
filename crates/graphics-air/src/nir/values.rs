//! Borrow the translator's value cache and save Mesa cursors. The cache
//! owns each zero-initialized aval separately, so insertion never moves
//! an earlier record. No record reference spans a recursive lookup.

#[cfg(not(feature = "comparison"))]
use super::texture::Operand;
use super::{Builder, Def, Local, Pred, memory, pointer::RawAddress};
use crate::air2nir::{
    analysis::Shape,
    constants::{self, Binding},
    pointer::{
        lower::Address,
        offset::{self, Resource, ResourceError},
    },
    texture::InlineSamplers,
};
use crate::llvm::pointer::PrivateVariable;
use crate::llvm::{
    Value,
    ir::{Instruction, constants::Global, gep, opcode},
    translate,
};
use crate::storage::{Diagnostic, Storage};
use core::ffi::c_void;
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

#[repr(C)]
pub(crate) struct Values<'a> {
    ctx: Ptr,
    pub(crate) b: Builder<'a>,
    layout: Ptr,
    slots: *mut InlineSamplers,
    count: *mut u32,
    failed: *const bool,
    pub(crate) int64: bool,
}

// The binding pass zeroes every slot before recording the output variables
// in return-value order. A null binding is a skipped output.
#[repr(C)]
pub(crate) struct Outputs<'a> {
    vars: [Local<'a>; MEMBERS],
    count: u32,
}

impl Outputs<'_> {
    pub(crate) fn len(&self) -> usize {
        self.count as usize
    }
}

#[repr(C)]
struct ResourceFields {
    records: *mut [Resource; 32],
    count: *mut u32,
    mask: *mut u32,
}

// air2nir.c stores scalar and pointer destinations in one list and
// aggregate destinations in another. Only the latter contain an array.
#[repr(C)]
struct Phi<'a> {
    value: Value<'a>,
    var: Ptr,
    which: Local<'a>,
    nonnull: Local<'a>,
}

#[derive(Clone, Copy)]
pub(crate) enum Destination<'a> {
    Scalar(Local<'a>),
    Pointer(Local<'a>, Option<Local<'a>>, Option<Local<'a>>),
    Struct(&'a [Local<'a>]),
}

const _: () = {
    type Out = Outputs<'static>;
    assert!(size_of::<Out>() == 200 && align_of::<Out>() == 8);
    assert!(offset_of!(Out, vars) == 0 && offset_of!(Out, count) == 192);
    assert!(size_of::<ResourceFields>() == 24 && align_of::<ResourceFields>() == 8);
    assert!(offset_of!(ResourceFields, records) == 0 && offset_of!(ResourceFields, count) == 8);
    assert!(offset_of!(ResourceFields, mask) == 16);
    type Dest = Phi<'static>;
    assert!(size_of::<Dest>() == 32 && align_of::<Dest>() == 8);
    assert!(offset_of!(Dest, value) == 0 && offset_of!(Dest, var) == 8);
    assert!(offset_of!(Dest, which) == 16 && offset_of!(Dest, nonnull) == 24);
    type Raw = Record<'static>;
    assert!(size_of::<Option<Entry<'static>>>() == 8);
    assert!(size_of::<Raw>() == 256 && align_of::<Raw>() == 8);
    assert!(offset_of!(Raw, kind) == 0 && offset_of!(Raw, def) == 8);
    assert!(offset_of!(Raw, members) == 16 && offset_of!(Raw, count) == 208);
    assert!(offset_of!(Raw, resource) == 212 && offset_of!(Raw, offset) == 216);
    assert!(offset_of!(Raw, nonnull) == 224 && offset_of!(Raw, private) == 232);
    assert!(offset_of!(Raw, candidates) == 240 && offset_of!(Raw, which) == 248);
    type Native = Values<'static>;
    assert!(size_of::<Native>() == 56 && align_of::<Native>() == 8);
    assert!(offset_of!(Native, ctx) == 0 && offset_of!(Native, b) == 8);
    assert!(offset_of!(Native, layout) == 16 && offset_of!(Native, slots) == 24);
    assert!(offset_of!(Native, count) == 32 && offset_of!(Native, failed) == 40);
    assert!(offset_of!(Native, int64) == 48);
};

// Mesa alone interprets the cursor, including its possible padding.
type Cursor = MaybeUninit<[u64; 2]>;

// SAFETY: The air2nir.c adapters use the same shader and module throughout
// each lookup. Only the translator owns the cache, and Mesa owns the shader.
unsafe extern "C" {
    fn pectin_air_phi_local<'a>(
        b: Builder<'a>,
        width: u32,
        bits: u32,
        float: bool,
        aggregate: bool,
    ) -> Local<'a>;
    fn pectin_air_record_scalar_phi<'a>(ctx: Ptr, v: Value<'a>, var: Local<'a>);
    fn pectin_air_record_struct_phi(ctx: Ptr, v: Value<'_>, vars: *const Ptr, count: u32);
    fn pectin_air_phi<'a>(ctx: Ptr, aggregate: bool, index: u32) -> *const Phi<'a>;
    fn pectin_air_cached<'a>(ctx: Ptr, v: Value<'a>) -> Option<Entry<'a>>;
    fn pectin_air_new<'a>(ctx: Ptr, v: Value<'a>, kind: u32) -> Entry<'a>;
    fn pectin_air_bound(ctx: Ptr, kind: u32, slot: u32, size: u32);
    fn pectin_air_private_array(b: Builder<'_>, words: u32) -> PrivateVariable;
    fn pectin_air_resource_fields(ctx: Ptr, sampler: bool) -> ResourceFields;
    fn pectin_air_access(ctx: Ptr, write: bool);
    fn pectin_air_store_output<'a>(ctx: Ptr, var: Local<'a>, def: Def<'a>);
    fn pectin_air_constant_table(b: Builder<'_>, bytes: *const u8, words: u32) -> PrivateVariable;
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
    pub(crate) fn failed(&self) -> bool {
        // SAFETY: The translator lends its initialized failure flag.
        unsafe { *self.failed }
    }

    pub(crate) fn error(&mut self) -> Diagnostic<'_> {
        // SAFETY: The exclusive borrow protects this context and its error
        // buffer. A previous diagnostic causes an empty buffer to be lent.
        unsafe { translate::error_buffer(self.ctx) }
    }

    pub(crate) fn phi_local(&self, width: u32, shape: Shape, aggregate: bool) -> Option<Local<'a>> {
        if !shape.supported() || !(1..=16).contains(&width) {
            return None;
        }
        // SAFETY: Keep the original GLSL width mapping. A null type
        // cannot produce a local in this implementation.
        unsafe { pectin_air_phi_local(self.b, width, shape.bits, shape.is_float, aggregate) }
            .optional()
    }

    pub(crate) fn record_scalar_phi(&mut self, v: Value<'a>, var: Local<'a>) {
        // SAFETY: Both handles stay live through the incoming edge pass.
        unsafe { pectin_air_record_scalar_phi(self.ctx, v, var) };
    }

    pub(crate) fn record_struct_phi(
        &mut self,
        v: Value<'a>,
        locals: [Option<Local<'a>>; MEMBERS],
        count: u32,
    ) {
        assert!(count <= MEMBERS as u32);
        assert_eq!(
            v.struct_types().map(|fields| fields.len()),
            Some(count as usize)
        );
        let vars = locals.map(|var| var.map_or(null_mut(), Local::as_ptr));
        // SAFETY: The adapter copies exactly this prefix into the shader's
        // arena synchronously. Missing locals can only follow a prior error.
        unsafe { pectin_air_record_struct_phi(self.ctx, v, vars.as_ptr(), count) };
    }

    pub(crate) fn phi(&self, aggregate: bool, index: u32) -> Option<(Value<'a>, Destination<'a>)> {
        // SAFETY: The checked entry is copied before any recursive lookup.
        // Each recorded variable is shader-owned. Aggregate arrays have one
        // slot per LLVM member, and neither list changes in the store pass.
        unsafe {
            let record = pectin_air_phi(self.ctx, aggregate, index).as_ref()?;
            let value = record.value;
            let dest = if aggregate {
                let count = value.struct_types()?.len();
                let members = if count == 0 {
                    &[]
                } else {
                    core::slice::from_raw_parts(record.var.cast::<Local<'a>>(), count)
                };
                if members.iter().any(|var| var.optional().is_none()) {
                    return None;
                }
                Destination::Struct(members)
            } else {
                let var = Local::from_ptr(record.var);
                if value.is_pointer() {
                    Destination::Pointer(var, record.which.optional(), record.nonnull.optional())
                } else {
                    Destination::Scalar(var)
                }
            };
            Some((value, dest))
        }
    }

    pub(crate) fn cached(&self, v: Value<'a>) -> Option<Entry<'a>> {
        // SAFETY: A hit belongs to this shader and stays live through emission.
        unsafe { pectin_air_cached(self.ctx, v) }
    }

    pub(crate) fn create(&mut self, v: Value<'a>, kind: u32) -> Entry<'a> {
        // SAFETY: The exclusive translator publishes a fresh zeroed record.
        unsafe { pectin_air_new(self.ctx, v, kind) }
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

    pub(crate) fn publish_address(&mut self, v: Value<'a>, address: Address<'a>) {
        let raw = RawAddress::encode(address);
        let entry = self.create(v, raw.root.kind);
        let record = self.edit(entry);
        record.resource = raw.root.resource;
        record.private = raw.root.private;
        record.candidates = raw.root.candidates;
        record.which = raw.which;
        record.offset = raw.offset;
        record.nonnull = raw.nn;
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

    pub(crate) fn store_output(
        &mut self,
        outputs: &Outputs<'a>,
        index: usize,
        def: Option<Def<'a>>,
    ) {
        if let (Some(var), Some(def)) = (outputs.vars[index].optional(), def) {
            // SAFETY: Binding created this output in the same shader. Mesa
            // widens narrow results and stores only the declared array lanes.
            unsafe { pectin_air_store_output(self.ctx, var, def) };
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
        let private = unsafe { pectin_air_private_array(self.b, words) };
        let kind = crate::air2nir::pointer::PRIVATE;
        let entry = self.create(v, kind);
        self.edit(entry).private = private;
        self.set_offset(entry, self.b.imm_int(0));
        // SAFETY: This only marks the current shader as using private storage.
        unsafe { pectin_air_bound(self.ctx, kind, 0, 0) };
    }

    pub(crate) fn resource_slot(
        &mut self,
        entry: Entry<'a>,
        sampler: bool,
    ) -> Result<u32, ResourceError> {
        let address = self.address(entry);
        // SAFETY: The exclusive context lends disjoint, initialized fields of
        // mf_air_info. Only shader definitions are inspected during this
        // borrow. The table, count and selected class mask stay in the caller.
        unsafe {
            let fields = pectin_air_resource_fields(self.ctx, sampler);
            offset::resource_slot(
                address,
                sampler,
                &mut *fields.records,
                &mut *fields.count,
                &mut *fields.mask,
            )
        }
    }

    pub(crate) fn mark_access(&mut self, write: bool) {
        // SAFETY: This updates only the selected field in this shader's info.
        unsafe { pectin_air_access(self.ctx, write) };
    }

    pub(crate) fn binding<'s>(&mut self, v: Value<'a>, storage: &'s Storage) -> Binding<'s> {
        assert!(v.is_global());
        // SAFETY: The call borrows the module's target layout and exclusively
        // lends the two disjoint initialized sampler fields. Binding cannot
        // reenter the cache and retains only the caller's temporary storage.
        unsafe {
            constants::bind(
                Global::borrow(v, self.layout),
                storage,
                self.b.compute(),
                self.b.shared_size(),
                &mut *self.slots,
                &mut *self.count,
            )
        }
    }

    pub(crate) fn publish_global(
        &mut self,
        v: Value<'a>,
        kind: u32,
        slot: u32,
        offset: Option<u32>,
        table: Option<&[u8]>,
        size: u32,
    ) -> Entry<'a> {
        let private = table.map_or(PrivateVariable::default(), |bytes| {
            assert!((4..=16384).contains(&bytes.len()) && bytes.len().is_multiple_of(4));
            // SAFETY: The complete word slice outlives the synchronous Mesa
            // stores. The returned local belongs to the current shader.
            unsafe { pectin_air_constant_table(self.b, bytes.as_ptr(), (bytes.len() / 4) as u32) }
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
        // SAFETY: Only shader metadata changes. No cache borrow is live,
        // and the slot is in range for a 32-bit sampler mask.
        unsafe { pectin_air_bound(self.ctx, kind, slot, size) };
        entry
    }

    #[cfg(not(feature = "comparison"))]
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

    #[cfg(not(feature = "comparison"))]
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
        unsafe { memory::decode(self.raw_address(entry)) }
    }

    pub(crate) fn address(&self, entry: Entry<'a>) -> Address<'a> {
        self.raw_address(entry).decode()
    }

    fn raw_address(&self, entry: Entry<'a>) -> RawAddress<'a> {
        let record = self.read(entry);
        RawAddress {
            root: crate::llvm::pointer::Pointer {
                kind: record.kind,
                resource: record.resource,
                private: record.private,
                candidates: record.candidates,
                nullable: !record.nonnull.0.is_null(),
            },
            offset: record.offset,
            nn: record.nonnull,
            which: record.which,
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

/// # Safety
/// Borrow one exclusive translator and its live shader, immutable module,
/// target layout, initialized sampler fields and failure flag. All records
/// and definitions must remain live until translation ends. The cache
/// allocator supplies zeroed, aligned storage. No callback may reenter.
// SAFETY: Sole definition of mf_air_get in air2nir.c.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_get<'a>(mut values: Values<'a>, v: Value<'a>) -> Option<Entry<'a>> {
    values.get(v)
}

/// # Safety
/// Follow mf_air_get's lifetime and exclusivity requirements.
// SAFETY: Sole definition of mf_air_getd in air2nir.c.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_getd<'a>(mut values: Values<'a>, v: Value<'a>) -> Ptr {
    values.plain(v).map_or(null_mut(), |d| d.0)
}
