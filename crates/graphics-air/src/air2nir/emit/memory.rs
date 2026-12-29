//! LLVM memory instructions and argument-buffer texture and sampler loads.

use crate::air2nir::{
    analysis,
    pointer::{GLOBAL, NULL, PRIVATE, SHARED, SSBO, TEXTURE, memory_kind, offset::ResourceError},
    values::SAMPLER,
};
use crate::llvm::{Value, ir::Instruction};
use crate::nir::{
    Def,
    values::{Entry, Values},
    vector_width,
};
use core::fmt::Write;

impl<'a> Values<'a> {
    pub(super) fn alloca(&mut self, inst: Instruction<'a>, count: Value<'a>) {
        let element = self.allocated_size(inst);
        let Some(count) = count.constant_uint() else {
            self.error().push(b"alloca with a run-time size");
            return;
        };
        let size = element.wrapping_mul(count);
        let words = (size.wrapping_add(3) / 4) as u32;
        if !(1..=4096).contains(&words) {
            let _ = write!(self.error(), "alloca of {size} bytes");
            return;
        }
        self.allocate_private(inst.value(), words);
    }

    pub(super) fn get_element_ptr(&mut self, v: Value<'a>, base: Value<'a>) {
        let pointer = self.get(base);
        if pointer.is_some_and(|p| self.kind(p) == NULL) {
            self.null(v);
            return;
        }
        let Some(p) = pointer.filter(|p| memory_kind(self.kind(*p))) else {
            self.error()
                .push(b"getelementptr on a pointer that is not a buffer");
            return;
        };
        let entry = self.create(v, self.kind(p));
        self.copy_base(entry, p);
        if let Some(origin) = self.offset(p) {
            let offset = self.gep(v);
            self.set_offset(entry, self.b.iadd(origin, offset));
        }
    }

    fn load_word(&mut self, pointer: Entry<'a>) -> Option<Def<'a>> {
        match self.memory_entry(pointer).load(self.b, 1, 32, 4, None) {
            Ok(def) => Some(def),
            Err(message) => {
                self.error().push(message.to_bytes());
                None
            }
        }
    }

    fn load_resource(&mut self, v: Value<'a>, pointer: Entry<'a>, sampler: bool) {
        let name = if sampler { "sampler" } else { "texture" };
        let slot = match self.resource_slot(pointer, sampler) {
            Ok(slot) => slot,
            Err(ResourceError::NotFixed) => {
                let _ = write!(
                    self.error(),
                    "{name} read from an argument buffer that is not at a fixed place"
                );
                return;
            }
            Err(ResourceError::Full) => {
                let _ = write!(
                    self.error(),
                    "more than 16 {name}s, with those in argument buffers"
                );
                return;
            }
        };
        let entry = self.create(v, if sampler { SAMPLER } else { TEXTURE });
        self.set_resource(entry, slot);
        if !sampler && let Some(value) = self.load_word(pointer) {
            self.set_nonnull(entry, self.b.ine_imm(value, 0));
        }
    }

    pub(super) fn load(&mut self, inst: Instruction<'a>, base: Value<'a>) {
        let v = inst.value();
        let Some(pointer) = self.get(base).filter(|p| {
            let kind = self.kind(*p);
            kind == NULL || memory_kind(kind)
        }) else {
            self.error()
                .push(b"load from an unsupported pointer or of an unsupported type");
            return;
        };
        if v.is_pointer() {
            if self.kind(pointer) == NULL {
                self.null(v);
            } else if let Some(name) = analysis::opaque_use(v, 0) {
                self.load_resource(v, pointer, name == c"sampler");
            } else {
                // The high word of an address is always zero. Register the
                // address read even if the low word could not be loaded.
                let entry = self.create(v, GLOBAL);
                if let Some(offset) = self.load_word(pointer) {
                    self.set_offset(entry, offset);
                }
                self.mark_access(false);
            }
            return;
        }
        let ty = inst.result_type();
        let Some(shape) = analysis::shape(ty.scalar, self.int64)
            .filter(|shape| shape.supported() && shape.bits >= 8 && vector_width(ty.components))
        else {
            self.error()
                .push(b"load from an unsupported pointer or of an unsupported type");
            return;
        };
        match self.memory_entry(pointer).load(
            self.b,
            ty.components,
            shape.bits,
            inst.alignment(),
            None,
        ) {
            Ok(def) => self.result(v, Some(def)),
            Err(message) => self.error().push(message.to_bytes()),
        }
    }

    pub(super) fn store(&mut self, inst: Instruction<'a>, value: Value<'a>, base: Value<'a>) {
        let value = self.plain(value);
        let pointer = self.get(base);
        if self.failed() || pointer.is_some_and(|p| self.kind(p) == NULL) {
            return;
        }
        let (Some(pointer), Some(value)) = (
            pointer.filter(|p| matches!(self.kind(*p), SSBO | SHARED | PRIVATE | GLOBAL)),
            value.filter(|v| v.bits() >= 8),
        ) else {
            self.error()
                .push(b"store to an unsupported pointer or type");
            return;
        };
        match self
            .memory_entry(pointer)
            .store(self.b, value, inst.alignment(), None, true)
        {
            Ok(true) => self.mark_access(true),
            Ok(false) => {}
            Err(message) => self.error().push(message.to_bytes()),
        }
    }
}
