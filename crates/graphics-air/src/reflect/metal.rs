//! Metal reflection construction from graphics/metal/reflection.h.
#![forbid(unsafe_code)]

use super::objects::{Metal, Owned, View};
use super::{ARRAY, Kind, POINTER, Reflection, STRUCT, TEXTURE, Type};

const BY_VALUE: u32 = 22;
const OPENCL_BUFFERS: [&core::ffi::CStr; 3] = [
    c"__global_offset_and_num_dims",
    c"__printf_buffer",
    c"__image_order_data_type_table",
];

impl View<'_, Type> {
    // Argument IDs, unlike byte offsets, use the AIR metadata's 32-bit width.
    fn ids(self) -> u32 {
        match self.data_type {
            ARRAY => self
                .length
                .wrapping_mul(self.element().map_or(1, Self::ids)),
            STRUCT => self.members().fold(1, |ids, member| {
                ids.max(member.id.wrapping_add(member.ty().ids()))
            }),
            _ => 1,
        }
    }
}

impl<'a> Metal<'a> {
    fn structure(&self, ty: View<'_, Type>, argument: bool) -> Owned<'a> {
        let Some(mut members) = self.members(ty) else {
            return self.nil();
        };
        for member in ty.members() {
            let details = self.details(member.ty(), argument);
            members.push(self.member(member, details));
        }
        self.new_structure(ty, members)
    }

    fn details(&self, ty: View<'_, Type>, argument: bool) -> Owned<'a> {
        match ty.data_type {
            STRUCT => self.structure(ty, argument),
            TEXTURE => self.texture(ty),
            POINTER => {
                let element = ty.element().map_or_else(
                    || self.nil(),
                    |child| self.details(child, ty.argument_buffer != 0),
                );
                self.pointer(ty, element)
            }
            ARRAY => {
                let element = ty
                    .element()
                    .map_or_else(|| self.nil(), |child| self.details(child, argument));
                let result = self.array(ty, &element);
                if argument {
                    result.set_stride(ty.element().map_or(1, View::ids));
                }
                result
            }
            // Numbers and samplers have no type object.
            _ => self.nil(),
        }
    }

    fn vertex_buffers(&self, attributes: u32) {
        let Some(vertex) = self.vertex() else {
            return;
        };
        let mut present = 0u32;
        let mut used = 0u32;
        for index in 0..31 {
            let attribute = vertex.attribute(index);
            if attribute.formatted && attribute.slot < 31 {
                present |= 1 << attribute.slot;
                if attributes & (1 << index) != 0 {
                    used |= 1 << attribute.slot;
                }
            }
        }
        let mut number = 0;
        for slot in 0..31 {
            if present & (1 << slot) != 0 {
                vertex.append(slot, number, used & (1 << slot) != 0);
                number += 1;
            }
        }
    }

    pub(super) fn project(&self, tree: View<'_, Reflection>, opencl: bool) {
        self.vertex_buffers(tree.attributes);
        let first = if opencl {
            OPENCL_BUFFERS.len() as u32
        } else {
            0
        };
        for binding in tree.bindings() {
            let object = match binding.kind {
                Kind::Buffer => {
                    let kind = if binding.by_value != 0 { BY_VALUE } else { 0 };
                    self.buffer(binding, binding.index.wrapping_add(first), kind)
                }
                Kind::ThreadgroupMemory => self.memory(binding),
                Kind::Texture => self.texture_binding(binding),
                Kind::Sampler => self.sampler(binding),
            };
            if binding.ty.data_type == STRUCT {
                object.attach(self.structure(binding.ty(), binding.argument_buffer != 0));
            }
            self.append(object);
        }
    }

    // Apple's OpenCL reads the two flags from the actual Metal bindings.
    // Convert by-value arguments before scanning for texture bindings. The
    // printf buffer remains inactive because this backend discards its output.
    pub(super) fn opencl(&self) {
        for binding in self.bindings() {
            if binding.kind() == BY_VALUE as usize {
                binding.make_buffer();
            }
        }
        let mut images = false;
        for binding in self.bindings() {
            images |= binding.kind() == 2;
        }
        for (index, name) in OPENCL_BUFFERS.into_iter().enumerate() {
            let printf = index == 1;
            let active = index == 0 || (index == 2 && images);
            let data = if printf { 45 } else { 33 };
            let bytes = if printf { 1 } else { 4 };
            self.insert(name, index as u32, printf, active, data, bytes);
        }
    }
}
