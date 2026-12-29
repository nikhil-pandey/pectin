//! Dispatch AIR and LLVM calls in the same order as air2nir.c. Each family
//! finishes its cache reads before publishing effects and a possible result.

use crate::air2nir::{
    call, imageblock, opencl,
    pointer::{SHARED, TEXTURE, builtins},
    texture,
    values::{AGGREGATE, SAMPLER},
};
use crate::llvm::ir::Instruction;
use crate::nir::{calls::Calls, memory_call, simd::Barrier, texture as tex, values::Values};
use core::{ffi::CStr, fmt::Write};

impl<'a> Values<'a> {
    pub(crate) fn emit_call(&mut self, inst: Instruction<'a>, calls: &mut Calls<'a>) {
        let count = inst.argument_count();
        let name = inst.callee_name();
        if self.texture_call(inst, count, calls) {
            return;
        }
        if name == b"air.discard_fragment" {
            self.b.demote();
            return;
        }
        if self.imageblock_call(inst, count, calls) {
            return;
        }
        if name.starts_with(b"air.atomic.fence") {
            self.b.workgroup_fence();
            return;
        }
        if name.starts_with(b"air.wg.barrier") {
            self.b.barrier(Barrier::Workgroup);
            return;
        }
        if name.starts_with(b"llvm.prefetch.")
            || name.starts_with(b"llvm.lifetime.")
            || name.starts_with(b"llvm.assume")
            || name.starts_with(b"llvm.experimental.noalias.scope.decl")
            || self.memory_intrinsic(inst, name)
            || (calls.opencl && self.opencl_call(inst, count))
        {
            return;
        }
        if (name.starts_with(b"air.atomic.")
            || (calls.opencl
                && (name.starts_with(b"air.vload")
                    || name.starts_with(b"air.vstore")
                    || name.starts_with(b"air.async_wg_"))))
            && self.memory_call(inst, count)
        {
            return;
        }
        self.arithmetic_call(inst, count, calls);
    }

    // Comparison diagnostics use the original C templates. They contain at
    // most one callee substitution and can include a byte limit on its name.
    fn call_error(&mut self, template: &CStr, name: &[u8]) {
        let mut message = self.error();
        let text = template.to_bytes();
        if let Some(index) = text.iter().position(|&b| b == b'%') {
            message.push(&text[..index]);
            if let Some(suffix) = text[index..].strip_prefix(b"%.60s") {
                message.push(&name[..name.len().min(60)]);
                message.push(suffix);
            } else if let Some(suffix) = text[index..].strip_prefix(b"%s") {
                message.push(name);
                message.push(suffix);
            }
        } else {
            message.push(text);
        }
    }

    fn texture_call(&mut self, inst: Instruction<'a>, count: u32, calls: &mut Calls<'a>) -> bool {
        use texture::Output;
        let b = self.b;
        let mut call = tex::Call::new(self, inst, count, calls.fragment);
        let mut effects = texture::Effects::default();
        let Some(result) = texture::emit(b, &mut call, &mut effects) else {
            return false;
        };
        calls.texture(self.info(), effects);
        let v = inst.value();
        match result {
            Err(error) => self.call_error(error, inst.callee_name()),
            Ok(Output::Value(def)) => self.result(v, Some(def)),
            Ok(Output::Sample(def)) => {
                let entry = self.create(v, AGGREGATE);
                self.set_member(entry, 0, Some(def));
                self.set_member(entry, 1, Some(b.imm_int_n(0, 8)));
                self.set_count(entry, 2);
            }
            Ok(Output::Texture) => {
                let entry = self.create(v, TEXTURE);
                self.set_resource(entry, u32::MAX);
            }
            Ok(Output::Sampler) => {
                self.create(v, SAMPLER);
            }
            Ok(Output::Store) => {}
        }
        true
    }

    fn imageblock_call(
        &mut self,
        inst: Instruction<'a>,
        count: u32,
        calls: &mut Calls<'a>,
    ) -> bool {
        use imageblock::{Output, Status};
        let b = self.b;
        let layout = calls.layout(self.info());
        let mut call = tex::Call::new(self, inst, count, false);
        let mut effects = imageblock::Effects::default();
        let result = imageblock::emit(b, &mut call, layout, &mut effects);
        let info = self.info();
        if let Some(slot @ 0..16) = effects.slot {
            info.texture_dim[slot as usize] = 0; // MF_AIR_TEX_2D
        }
        info.imageblock_min_w = info.imageblock_min_w.max(effects.min_w);
        info.imageblock_min_h = info.imageblock_min_h.max(effects.min_h);
        let v = inst.value();
        match result {
            Err(Status::Other) => return false,
            Ok(Output::Value(def)) => self.result(v, Some(def)),
            Ok(Output::Shared(offset)) => {
                let entry = self.create(v, SHARED);
                self.set_offset(entry, offset);
            }
            Ok(Output::Null) => {
                self.null(v);
            }
            Ok(Output::Store) => {}
            Err(status) => self.imageblock_error(status, inst.callee_name(), count, effects.detail),
        }
        true
    }

    fn imageblock_error(
        &mut self,
        status: imageblock::Status,
        name: &[u8],
        count: u32,
        detail: u32,
    ) {
        use imageblock::Status;
        let mut message = self.error();
        match status {
            Status::Conflict => {
                let slot = 15_u32.wrapping_sub(detail);
                let _ = write!(
                    message,
                    "texture {slot} is both an argument and render target {detail}'s tile memory"
                );
                return;
            }
            Status::Sample => {
                let _ = write!(
                    message,
                    "air.imageblock_data with non-zero sample/layer operand {detail}"
                );
                return;
            }
            _ => {}
        }
        message.push(name);
        match status {
            Status::NoArgument => message.push(b": no implicit imageblock argument"),
            Status::Operands => message.push(b": unexpected operands"),
            Status::Variable => message.push(b" with a variable member or a sample/layer other than 0 (multisampled tile memory)"),
            Status::Member => {
                let _ = write!(message, ": no render target member at byte {detail} of the imageblock");
            }
            Status::Coord => message.push(b" requires a 2-component coordinate"),
            Status::Integer => message.push(b": integer tile memory is not supported"),
            Status::Arity => {
                let _ = write!(message, " with {count} operands");
            }
            Status::Pixel => {
                message.push(b" unsupported pixel type ");
                message.push(name.rsplit(|&b| b == b'.').next().unwrap_or_default());
            }
            Status::Texture => message.push(b" on non-texture"),
            Status::Slice => message.push(b" with non-imageblock slice pointer"),
            _ => {}
        }
    }

    fn opencl_call(&mut self, inst: Instruction<'a>, count: u32) -> bool {
        let b = self.b;
        let mut call = tex::Call::new(self, inst, count, false);
        let mut mask = 0;
        let result = opencl::query(b, &mut call, &mut mask);
        let name = inst.callee_name();
        let v = inst.value();
        if !matches!(result, Err(opencl::Error::Other)) {
            self.info().buffer_mask |= mask;
            match result {
                Err(opencl::Error::InvalidTexture) => {
                    self.call_error(c"%s of a texture that is not an argument", name);
                }
                Ok(Some(def)) => self.result(v, Some(def)),
                _ => {}
            }
            return true;
        }
        if name == b"printf" {
            // Keep the original zero result without forwarding kernel output.
            self.result(v, Some(b.imm_int(0)));
            return true;
        }
        if !name.starts_with(b"air.shuffle.") && !name.starts_with(b"air.shuffle2.") {
            return false;
        }
        let mut operand = |i| inst.operands().nth(i as usize).and_then(|v| self.plain(v));
        let first = operand(0);
        let second = if count == 3 { operand(1) } else { None };
        let mask = count.checked_sub(1).and_then(operand);
        if !self.failed() {
            let def = first
                .zip(mask)
                .and_then(|(x, mask)| opencl::shuffle(b, x, second, mask));
            if def.is_some() {
                self.result(v, def);
            } else {
                self.error()
                    .push(b"OpenCL shuffle inputs have different element widths");
            }
        }
        true
    }

    fn memory_call(&mut self, inst: Instruction<'a>, count: u32) -> bool {
        let b = self.b;
        let mut call = memory_call::Call::new(self, inst, count);
        let mut effects = builtins::Effects::default();
        let result = builtins::emit(b, &mut call, &mut effects);
        if effects.writes_memory {
            b.writes_memory();
        }
        if effects.writes_addresses {
            self.mark_access(true);
        }
        if let Err(builtins::Error::Message(error)) = result {
            self.call_error(error, inst.callee_name());
        }
        if let Some(def) = effects.value {
            self.result(inst.value(), Some(def));
        }
        !matches!(result, Err(builtins::Error::Other))
    }

    fn arithmetic_call(&mut self, inst: Instruction<'a>, count: u32, calls: &mut Calls<'a>) {
        let b = self.b;
        let mut call = memory_call::Call::new(self, inst, count);
        let mut effects = call::Effects {
            has_subgroups: false,
            normalized: [0; 96],
            store: Ok(false),
        };
        let result = call::emit(b, &mut call, calls.opencl, calls.tile(), &mut effects);
        calls.subgroups(effects.has_subgroups);
        // A failed secondary store leaves the primary result available.
        match effects.store {
            Ok(true) => self.mark_access(true),
            Ok(false) => {}
            Err(message) => self.error().push(message.to_bytes()),
        }
        match result {
            Ok(call::Output::Value(def)) => self.result(inst.value(), Some(def)),
            Ok(call::Output::Demote) => b.demote(),
            Ok(call::Output::Barrier) | Err(call::Error::Lookup) => {}
            Err(call::Error::ReverseBits(bits)) => {
                let _ = write!(self.error(), "air.reverse_bits unsupported bit size {bits}");
            }
            Err(call::Error::Message(error)) => {
                let normalized = effects
                    .normalized
                    .split(|&b| b == 0)
                    .next()
                    .unwrap_or_default();
                let name = if normalized.is_empty() {
                    inst.callee_name()
                } else {
                    normalized
                };
                self.call_error(error, name);
            }
        }
    }
}
