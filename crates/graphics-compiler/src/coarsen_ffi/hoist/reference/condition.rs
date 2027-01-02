//! Original scalar matcher for a condition that selects invocation zero.
//! Follow Mesa swizzles directly, independently of the hoist planner.
use super::super::{Def, Scalar};

#[derive(Clone, Copy)]
struct Term<'a> {
    value: Def<'a>,
    channel: u32,
    depth: u8,
}

impl<'a> Term<'a> {
    fn name(self, ty: u8) -> &'static [u8] {
        if self.depth > 12 {
            return &[];
        }
        // SAFETY: The shader is immutable for this read-only walk.
        let fields = unsafe { Scalar::new(self.value, self.channel).inspect() };
        if fields.ty == ty { fields.name } else { &[] }
    }

    fn source(self, index: u32, channel: u32) -> Self {
        // SAFETY: Only a matching ALU opcode requests a source. The
        // borrowed producer remains linked through this read.
        let (source, swizzle) = unsafe {
            Scalar::new(self.value, self.channel)
                .inspect()
                .input(index, channel)
        };
        Self {
            value: source.expect("condition operand"),
            channel: swizzle.into(),
            depth: self.depth + 1,
        }
    }

    fn input(self, index: u32) -> Self {
        self.source(index, self.channel)
    }

    fn literal(self) -> Option<u32> {
        // SAFETY: All producers remain attached until the matcher returns.
        unsafe { Scalar::new(self.value, self.channel).fixture_constant(self.depth) }
    }

    fn leaf(self) -> Option<u32> {
        match self.name(4) {
            b"load_local_invocation_id" => return Some(self.channel),
            b"load_local_invocation_index" => return Some(3),
            _ => {}
        }
        match self.name(0) {
            b"mov" | b"u2u8" | b"u2u16" | b"u2u32" | b"i2i8" | b"i2i16" | b"i2i32" => {
                self.input(0).leaf()
            }
            b"vec2" | b"vec3" | b"vec4" => self.source(self.channel, 0).leaf(),
            _ => None,
        }
    }

    fn scaled_y(self) -> bool {
        match self.name(0) {
            b"mov" | b"u2u16" | b"u2u32" | b"i2i16" | b"i2i32" => self.input(0).scaled_y(),
            b"imul" => {
                let a = self.input(0);
                let b = self.input(1);
                (a.leaf() == Some(1) && matches!(b.literal(), Some(1..=64)))
                    || (b.leaf() == Some(1) && matches!(a.literal(), Some(1..=64)))
            }
            b"ishl" => {
                self.input(0).leaf() == Some(1) && matches!(self.input(1).literal(), Some(0..=6))
            }
            _ => false,
        }
    }

    fn zero(self, local: [u32; 3]) -> bool {
        let leaf = self.leaf();
        if leaf == Some(3) || (leaf == Some(0) && local[1..] == [1, 1]) {
            return true;
        }
        match self.name(0) {
            b"mov" | b"u2u16" | b"u2u32" | b"i2i16" | b"i2i32" => self.input(0).zero(local),
            b"ior" => {
                let a = self.input(0);
                let b = self.input(1);
                let axes = (a.leaf(), b.leaf());
                if local[2] == 1 && matches!(axes, (Some(0), Some(1)) | (Some(1), Some(0))) {
                    return true;
                }
                let plane = [local[0], local[1], 1];
                (axes.1 == Some(2) && a.zero(plane)) || (axes.0 == Some(2) && b.zero(plane))
            }
            b"iadd" if local[2] == 1 => {
                let a = self.input(0);
                let b = self.input(1);
                (a.leaf() == Some(0) && b.scaled_y()) || (b.leaf() == Some(0) && a.scaled_y())
            }
            _ => false,
        }
    }

    fn compared_component(self, equal: bool) -> Option<u32> {
        match self.name(0) {
            b"mov" => return self.input(0).compared_component(equal),
            b"inot" => return self.input(0).compared_component(!equal),
            b"ieq" if equal => {}
            b"ine" if !equal => {}
            _ => return None,
        }
        for index in [0, 1] {
            if self.input(1 - index).literal() == Some(0)
                && let Some(axis @ 0..=2) = self.input(index).leaf()
            {
                return Some(axis);
            }
        }
        None
    }

    fn condition(self, truth: bool, local: [u32; 3]) -> bool {
        let name = self.name(0);
        if name == b"mov" || name == b"inot" {
            return self.input(0).condition(truth ^ (name == b"inot"), local);
        }
        if name == (if truth { b"ieq" } else { b"ine" }) {
            let a = self.input(0);
            let b = self.input(1);
            return (b.literal() == Some(0) && a.zero(local))
                || (a.literal() == Some(0) && b.zero(local));
        }
        if local[2] == 1 && ((truth && name == b"iand") || (!truth && name == b"ior")) {
            let x = self.input(0).compared_component(truth);
            let y = self.input(1).compared_component(truth);
            return matches!((x, y), (Some(0), Some(1)) | (Some(1), Some(0)));
        }
        false
    }
}

/// # Safety
/// Keep the condition and every producer attached during this read-only walk.
pub(super) unsafe fn matches(value: Def<'_>, truth: bool, local: [u32; 3]) -> bool {
    Term {
        value,
        channel: 0,
        depth: 0,
    }
    .condition(truth, local)
}
