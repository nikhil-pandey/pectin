//! Resolve one shader's LLVM operands. Globals and numeric constants dominate
//! every use. Constant-expression addresses follow their cached base pointer.

use super::{
    analysis,
    constants::Binding,
    flow::Destination,
    instruction,
    pointer::{self, NULL, PRIVATE, SHARED, TEXTURE, offset},
};
use crate::llvm::{
    Value,
    ir::{Type, opcode},
};
use crate::nir::{
    Def, Local, LocalType,
    values::{Entry, MEMBERS, Values},
    vector_width,
};
use crate::storage::{Allocation, Diagnostic, Storage};
use core::fmt::Write;

// enum aval_kind is checked in air_analysis.h.
pub(super) const VALUE: u32 = 0;
pub(super) const AGGREGATE: u32 = 1;
pub(super) const SAMPLER: u32 = 9;

fn clipped(message: &mut Diagnostic<'_>, text: &[u8], limit: usize) {
    let text = &text[..text.len().min(limit)];
    message.push(text.split(|&byte| byte == 0).next().unwrap_or_default());
}

impl<'a> Values<'a> {
    fn global(&mut self, v: Value<'a>) -> Option<Entry<'a>> {
        let storage = Storage::default();
        let binding = self.binding(v, &storage);
        let (kind, slot, offset, table, size) = match binding {
            Binding::Shared { offset, end } => (SHARED, 0, Some(offset), None, end),
            Binding::Sampler(slot) => (SAMPLER, slot, None, None, 0),
            Binding::Table(bytes) => (PRIVATE, 0, Some(0), Some(bytes), 0),
            Binding::Full => {
                self.error()
                    .push(b"more than 8 distinct constexpr samplers");
                return None;
            }
            Binding::Unsupported => {
                let mut message = self.error();
                message.push(b"global variable ");
                clipped(&mut message, v.name().unwrap_or_default(), 60);
                message.push(b" not supported yet");
                return None;
            }
            Binding::BadInitializer | Binding::BadSize(_) => {
                let mut message = self.error();
                message.push(b"constant table ");
                clipped(&mut message, v.name().unwrap_or_default(), 60);
                if let Binding::BadSize(size) = binding {
                    let _ = write!(message, " of {size} bytes");
                } else {
                    message.push(b": unsupported initialiser");
                }
                return None;
            }
        };
        let entry = self.publish_global(v, kind, slot, offset, table);
        match kind {
            SHARED => {
                self.b.shared_layout();
                self.b.set_shared_size(size);
            }
            SAMPLER => self.info().sampler_mask |= 1 << slot,
            _ => self.mark_private(),
        }
        Some(entry)
    }

    pub(super) fn null(&mut self, v: Value<'a>) -> Entry<'a> {
        let entry = self.create(v, NULL);
        self.set_resource(entry, u32::MAX);
        entry
    }

    pub(crate) fn get(&mut self, v: Value<'a>) -> Option<Entry<'a>> {
        if let Some(entry) = self.cached(v) {
            return Some(entry);
        }
        let b = self.b;
        if v.is_global() {
            return b.at_constant(None, || self.global(v));
        }
        if !v.constant() {
            let mut message = self.error();
            message.push(b"value used before definition: ");
            v.describe(false, |text| clipped(&mut message, text, 120));
            return None;
        }
        if let Some((base, op)) = v.pointer_expression() {
            let base = self.get(base)?;
            let kind = self.kind(base);
            if kind == NULL {
                return Some(self.null(v));
            }
            if !pointer::memory_kind(kind) {
                self.error()
                    .push(b"constant-expression pointer into something that is not memory");
                return None;
            }
            let origin = self.offset(base)?;
            return Some(b.at_constant(Some(origin), || {
                let entry = self.create(v, kind);
                self.copy_base(entry, base);
                let offset = if op == opcode::GET_ELEMENT_PTR {
                    b.iadd(origin, self.gep(v))
                } else {
                    origin
                };
                self.set_offset(entry, offset);
                entry
            }));
        }
        if let Some(members) = v.struct_members() {
            let count = members.count();
            if count > MEMBERS as u32 {
                let _ = write!(
                    self.error(),
                    "constant struct with {count} members (max {MEMBERS})"
                );
                return None;
            }
            // Publish the aggregate before looking up its elements. A failed
            // member leaves the same partially initialized cache record.
            let entry = self.create(v, AGGREGATE);
            self.set_count(entry, count);
            for index in 0..count {
                let def = self.plain(members.get(index));
                self.set_member(entry, index, def);
                if self.failed() {
                    return None;
                }
            }
            return Some(entry);
        }
        let ty = v.value_type()?;
        let Some(shape) = analysis::shape(ty.scalar, self.int64)
            .filter(|shape| shape.supported() && vector_width(ty.components))
        else {
            // Specialization can leave unused textures as undef pointers.
            if v.is_pointer() && (v.null_constant() || v.undef_or_poison()) {
                return Some(self.null(v));
            }
            let mut message = self.error();
            message.push(b"unsupported constant of type ");
            v.describe(true, |text| clipped(&mut message, text, 80));
            return None;
        };
        let def = b.at_constant(None, || {
            instruction::numeric_constant(b, v, ty.components, shape.bits)
        });
        let Some(def) = def else {
            self.error().push(if v.is_vector() {
                b"unsupported vector constant element"
            } else {
                b"unsupported constant"
            });
            return None;
        };
        let entry = self.create(v, VALUE);
        self.set_definition(entry, def);
        Some(entry)
    }

    pub(crate) fn plain(&mut self, v: Value<'a>) -> Option<Def<'a>> {
        let Some(entry) = self.get(v) else {
            // Keep the builder usable after failure. The shader is discarded.
            return self.failed().then(|| self.b.undef(1, 32));
        };
        let kind = self.kind(entry);
        if kind != VALUE {
            let label = match kind {
                AGGREGATE => "struct",
                NULL => "null pointer",
                TEXTURE => "texture",
                kind if pointer::memory_kind(kind) => "memory pointer",
                _ => "sampler",
            };
            let mut message = self.error();
            let _ = write!(message, "expected a plain value, got a {label}: ");
            v.describe(false, |text| clipped(&mut message, text, 100));
            return Some(self.b.undef(1, 32));
        }
        let def = self.definition(entry)?;
        if !vector_width(def.components()) {
            let _ = write!(
                self.error(),
                "unsupported vector of {} components",
                def.components()
            );
            return Some(self.b.undef(1, 32));
        }
        Some(def)
    }

    fn phi_variable(&mut self, v: Value<'a>, ty: Type, aggregate: bool) -> Option<Local<'a>> {
        let name = if aggregate { c"sphi" } else { c"phi" };
        let local = analysis::shape(ty.scalar, self.int64).and_then(|shape| {
            let kind = match (shape.bits, shape.is_float) {
                (1, _) => LocalType::Bool,
                (8, _) => LocalType::Uint8,
                (16, true) => LocalType::Float16,
                (16, false) => LocalType::Uint16,
                (32, true) => LocalType::Float,
                (32, false) => LocalType::Uint,
                (64, _) => LocalType::Uint64,
                _ => return None,
            };
            self.phi_local(ty.components, kind, name)
        });
        if local.is_none() {
            let mut message = self.error();
            message.push(b"phi of type ");
            v.describe(true, |text| clipped(&mut message, text, 80));
            message.push(b" not supported yet");
        }
        local
    }

    pub(super) fn count_phi(&mut self) {
        let info = self.info();
        info.phis = info.phis.wrapping_add(1);
    }

    // Scalar phis become visible only after their temporary has been loaded.
    pub(super) fn define_phi(&mut self, v: Value<'a>) -> bool {
        if v.is_pointer() {
            return pointer::define_phi(self, v);
        }
        if let Some(fields) = v.struct_types() {
            let count = fields.len();
            if count > MEMBERS {
                let _ = write!(self.error(), "phi of a struct with {count} members");
                return false;
            }
            // Publish an aggregate before its members, just like a constant struct.
            let entry = self.create(v, AGGREGATE);
            self.set_count(entry, count as u32);
            let Allocation(locals) = self.phi_storage.phi_slots(count);
            for (index, ty) in fields.enumerate() {
                if self.failed() {
                    break;
                }
                let Some(var) = self.phi_variable(v, ty, true) else {
                    return false;
                };
                locals[index] = Some(var);
                self.set_member(entry, index as u32, Some(self.b.load(var)));
            }
            self.aggregate_phis
                .push(self.phi_storage, v, Destination::Struct(locals));
            self.count_phi();
        } else {
            let Some(var) = v
                .value_type()
                .and_then(|ty| self.phi_variable(v, ty, false))
            else {
                return false;
            };
            self.phis
                .push(self.phi_storage, v, Destination::Scalar(var));
            self.count_phi();
            let def = self.b.load(var);
            let entry = self.create(v, VALUE);
            self.set_definition(entry, def);
        }
        true
    }

    // The predecessor cursor is already set. A failed resolution may still
    // produce an undef or a partial record. Keep the original store order.
    pub(crate) fn store_phi(
        &mut self,
        phi: Value<'a>,
        dest: Destination<'a>,
        value: Value<'a>,
    ) -> bool {
        match dest {
            Destination::Struct(vars) => {
                let Some(entry) = self
                    .get(value)
                    .filter(|&entry| self.kind(entry) == AGGREGATE)
                else {
                    self.error()
                        .push(b"struct phi with a non-struct incoming value");
                    return false;
                };
                for (index, &var) in vars.iter().flatten().enumerate() {
                    if let Some(def) = self.member(entry, index) {
                        self.b.store(var, def);
                    }
                }
            }
            Destination::Pointer(offset, which, nonnull) => {
                let incoming = self.get(value);
                let target = self.get(phi);
                let (Some(incoming), Some(target)) = (incoming, target) else {
                    return false;
                };
                if let Err(message) = pointer::lower::store_phi(
                    self.b,
                    self.address(target).root,
                    self.address(incoming),
                    offset,
                    which,
                    nonnull,
                ) {
                    self.error().push(message.to_bytes());
                    return false;
                }
            }
            Destination::Scalar(var) => {
                if let Some(def) = self.plain(value) {
                    self.b.store(var, def);
                }
            }
        }
        !self.failed()
    }

    pub(crate) fn gep(&mut self, v: Value<'a>) -> Def<'a> {
        if self.failed() {
            return self.b.imm_int(0);
        }
        let indices = self.indices(v);
        let (offset, supported) = offset::gep(self.b, indices, |index| {
            Some((self.plain(index)?, self.failed()))
        });
        if !supported {
            self.error().push(b"getelementptr into unsupported type");
        }
        offset
    }
}
