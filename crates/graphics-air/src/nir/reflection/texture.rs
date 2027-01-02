//! Compare both texture stages and all six bindings. Keep the order of the
//! operands, so exchanging two equally typed gradients cannot pass unnoticed.
use super::{Builder, Def, Texel, diagnostic, undef};
use crate::air2nir::texture::{self, Output};
use crate::llvm::{Value, ir::Instruction};
use crate::nir::{
    fixture::Shader,
    texture::{Call, Lookup, Operand},
};
use core::marker::PhantomData;
use core::ptr::null_mut;
use std::vec::Vec;

mod reference;

const SSBO: u32 = 3;
const NULL: u32 = 7;
const TEXTURE: u32 = 8;
const SAMPLER: u32 = 9;

#[derive(Clone, Copy)]
struct Binding<'a> {
    kind: u32,
    slot: u32,
    nonnull: Option<Def<'a>>,
}

struct Context<'a> {
    b: Builder<'a>,
    inst: Instruction<'a>,
    fragment: bool,
    tex: Binding<'a>,
    sampler: Binding<'a>,
    operands: Vec<usize>,
    dimensions: [u8; 16],
    gradients: bool,
}

impl<'a> Context<'a> {
    fn plain(&mut self, value: Value<'a>) -> Def<'a> {
        self.operands.push(value.identity());
        undef(self.b, value)
    }

    fn actual(&mut self) -> Option<Result<Output<'a>, &'static [u8]>> {
        let inst = self.inst;
        let b = self.b;
        let mut call = Call {
            inst,
            count: inst.argument_count(),
            fragment: self.fragment,
            int64: true,
            lookup: self,
        };
        let mut effects = texture::Effects::default();
        let result = texture::emit(b, &mut call, &mut effects)?;
        if let Some(slot @ 0..16) = effects.slot {
            call.lookup.dimensions[slot as usize] = effects.dimension;
        }
        call.lookup.gradients = effects.gradients;
        Some(result.map_err(core::ffi::CStr::to_bytes))
    }
}

impl<'a> Lookup<'a> for &mut Context<'a> {
    fn definition(&mut self, value: Value<'a>, _keep_undef: bool) -> Option<Def<'a>> {
        Some(self.plain(value))
    }

    fn binding(&mut self, value: Value<'a>) -> Operand<'a> {
        let res = if value == self.inst.operands().next().unwrap() {
            self.tex
        } else {
            self.sampler
        };
        Operand {
            def: res.nonnull.unwrap_or(Def(null_mut(), PhantomData)),
            kind: res.kind,
            slot: res.slot,
        }
    }
}

#[derive(PartialEq)]
struct Graph {
    operands: Vec<usize>,
    result: Option<ResultGraph>,
}

#[derive(PartialEq)]
struct ResultGraph {
    kind: u32,
    slot: u32,
    members: u32,
    gradients: bool,
    dimensions: [u8; 16],
    error: Vec<u8>,
    bytes: Vec<u8>,
}

fn graph(inst: Instruction<'_>, fragment: bool, mode: u32, reference: bool) -> Graph {
    let mut shader = Shader::simple(c"texture", fragment, false);
    let b = shader.builder();
    let mut c = Context {
        b,
        inst,
        fragment,
        tex: Binding {
            kind: match mode {
                1 => NULL,
                2 => SSBO,
                _ => TEXTURE,
            },
            slot: if mode == 3 { u32::MAX } else { 3 },
            nonnull: (mode == 5).then(|| b.undef(1, 1)),
        },
        sampler: Binding {
            kind: if mode == 4 { NULL } else { SAMPLER },
            slot: 7,
            nonnull: None,
        },
        operands: Vec::new(),
        dimensions: [0xff; 16],
        gradients: false,
    };
    let result = if reference { c.reference() } else { c.actual() };
    let Some(result) = result else {
        return Graph {
            operands: c.operands,
            result: None,
        };
    };
    let mut error = Vec::new();
    let (kind, slot, members) = match result {
        Ok(Output::Value(def)) => {
            b.bit_not(def);
            (0, 0, 0)
        }
        Ok(Output::Sample(def)) => {
            let status = b.imm_int_n(0, 8);
            b.bit_not(def);
            b.bit_not(status);
            (1, 0, 2)
        }
        Ok(Output::Sampler) => (SAMPLER, 0, 0),
        Ok(Output::Texture) => (TEXTURE, u32::MAX, 0),
        Ok(Output::Store) => (0, 0, 0),
        Err(message) => {
            error = diagnostic(message, inst.callee_name());
            error.truncate(255);
            (0, 0, 0)
        }
    };
    Graph {
        operands: c.operands,
        result: Some(ResultGraph {
            kind,
            slot,
            members,
            gradients: c.gradients,
            dimensions: c.dimensions,
            error,
            bytes: shader.serialize(None).expect("serialize texture").to_vec(),
        }),
    }
}

pub(crate) fn compare(inst: Instruction<'_>) -> usize {
    let mut checked = 0;
    for (fragment, stage) in [(false, 5), (true, 4)] {
        for mode in 0..6 {
            let old = graph(inst, fragment, mode, true);
            let actual = graph(inst, fragment, mode, false);
            assert!(
                old == actual,
                "texture mismatch at stage {stage} mode {mode}, {}",
                inst.text()
            );
            if old.result.is_none() {
                break;
            }
            checked += 1;
        }
    }
    checked
}
