//! Compare full shader control flow and shared mailbox layout before
//! coarsening. Independently inspect the first merge phi in escaping cases.
use super::{Alu, Def, OfflineDevice, Ptr};
use crate::coarsen_ffi::passes::workload::hoist;
use crate::sampling_nir::imageblock::{
    Jump, nir_pop_if, nir_pop_loop, nir_push_if, nir_push_loop, pectin_ib_jump,
};
use crate::sampling_nir::{Pred, fixture::*};

// SAFETY: The native comparison exposes the inline functions from nir.h.
// Their pointers and the predecessor array live with the current shader.
unsafe extern "C" {
    fn nir_block_cf_tree_next(block: Ptr) -> Ptr;
    safe static pectin_first_phi: unsafe extern "C" fn(Ptr) -> Ptr;
    safe static pectin_num_preds: unsafe extern "C" fn(Ptr) -> usize;
    safe static pectin_pred_begin: unsafe extern "C" fn(Ptr) -> *const Ptr;
    safe static pectin_phi_src: unsafe extern "C" fn(Ptr, Ptr) -> Ptr;
}

fn merge_sources(fixture: &Fixture) -> (usize, usize) {
    use crate::nir_ffi::{pectin_sample_inline_shader_get_entrypoint, start_block};
    // SAFETY: The workload has just validated the complete shader and keeps
    // the control-flow tree and all phi sources immutable through this walk.
    unsafe {
        let entry = pectin_sample_inline_shader_get_entrypoint(fixture.shader(None));
        let mut block = start_block(entry);
        while !block.is_null() {
            let phi = pectin_first_phi(block);
            if !phi.is_null() {
                let count = pectin_num_preds(block);
                let preds = pectin_pred_begin(block);
                let mut live = 0;
                for index in 0..count {
                    let source = pectin_phi_src(phi, *preds.add(index));
                    // compiler_abi.c checks nir_phi_src.src.ssa at byte 48.
                    if !source.is_null() && !(*source.byte_add(48).cast::<Ptr>()).is_null() {
                        live += 1;
                    }
                }
                return (count, live);
            }
            block = nir_block_cf_tree_next(block);
        }
    }
    (0, 0)
}

#[derive(Clone, Copy)]
enum Condition {
    Index,
    Reverse,
    NotEqual,
    Invert,
    LocalX,
    LocalY,
    XyOr,
    YxOr,
    XyzOr,
    ZyxOr,
    Scaled,
    ReverseMul,
    ScaleZero,
    Scale65,
    Shift,
    Shift7,
    XyAnd,
    YxNe,
    SameAxis,
    Swizzle,
    Cast8,
    Cast16,
    Deep,
    Nonzero,
    Uniform,
}

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Simple,
    OtherSide,
    TwoSided,
    SideEffect,
    Escape,
    Nested,
    UniformOuter,
    BarrierInside,
    Multiple,
    Indirect,
    IndirectInside,
    Parallel,
    InLoop,
    LoopInside,
    Repeated,
    Unguarded,
    EscapeThenFlush,
    PredefinedMerge,
}

#[derive(Clone, Copy, PartialEq)]
enum Context {
    End,
    PreBarrier,
    PostBarrier,
    PostMemory,
    PostReturn,
    NextGuard,
    NextFlush,
}

use Condition::*;
use Context::*;
use Shape::*;

fn condition(b: Alu<'_>, kind: Condition) -> Pred<'_> {
    let tid = b.local_index();
    let lid = b.load_local_invocation_id();
    let x = b.channel(lid, 0);
    let y = b.channel(lid, 1);
    let z = b.channel(lid, 2);
    let value = match kind {
        Index => tid,
        Reverse => return b.ieq(b.imm_int(0), tid),
        NotEqual => return b.ine_imm(tid, 0),
        Invert => return b.inot(b.ine_imm(tid, 0)),
        LocalX => x,
        LocalY => y,
        XyOr => b.bit_or(x, y),
        YxOr => b.bit_or(y, x),
        XyzOr => b.bit_or(b.bit_or(x, y), z),
        ZyxOr => b.bit_or(z, b.bit_or(y, x)),
        Scaled => b.iadd(x, b.imul(y, b.imm_int(64))),
        ReverseMul => b.iadd(b.imul(b.imm_int(3), y), x),
        ScaleZero => b.iadd(x, b.imul(y, b.imm_int(0))),
        Scale65 => b.iadd(x, b.imul(y, b.imm_int(65))),
        Shift => b.iadd(x, b.ishl_imm(y, 6)),
        Shift7 => b.iadd(x, b.ishl_imm(y, 7)),
        XyAnd => return b.iand(b.ieq_imm(x, 0), b.inot(b.ine_imm(y, 0))),
        YxNe => {
            return b.ior(b.ine_imm(y, 0), b.ine_imm(x, 0));
        }
        SameAxis => return b.iand(b.ieq_imm(x, 0), b.ieq_imm(x, 0)),
        Swizzle => b.channel(b.vec4(z, x, tid, y), 2),
        Cast8 => b.widen(b.u2u8(tid), false),
        Cast16 => b.i2i32(b.i2i16(b.bit_or(x, y))),
        Deep => (0..14).fold(tid, |value, _| b.mov(value)),
        Nonzero => return b.ieq_imm(tid, 1),
        Uniform => b.channel(b.load_workgroup_id(), 0),
    };
    b.ieq_imm(value, 0)
}

fn side_effect<'a>(b: Alu<'a>, value: Def<'a>) {
    b.store_shared(value, b.imm_int(0), 0, 4, 0, 1);
}

struct Probe {
    kind: Condition,
    shape: Shape,
    context: Context,
    local: [u32; 3],
    format: u32,
}

impl Probe {
    fn flush<'a>(&self, b: Alu<'a>, shape: Shape, base: Def<'a>) {
        let mut slot = if shape == Indirect {
            base
        } else {
            b.imm_int(2)
        };
        if shape == IndirectInside {
            slot = b.local_index();
        }
        let wg = b.load_workgroup_id();
        let dst = b.vec4(
            b.channel(wg, 0),
            b.channel(wg, 1),
            b.imm_int(8),
            b.imm_int(5),
        );
        b.imageblock_store(
            [
                slot,
                dst,
                b.imm_int(4),
                b.imm_ivec4(2, 3, 0, 0),
                b.imm_int(1),
            ],
            self.format,
            shape == Parallel,
        );
    }

    fn guarded<'a>(&self, b: Alu<'a>, test: Pred<'a>, base: Def<'a>, shape: Shape) {
        if shape == Unguarded {
            self.flush(b, Simple, base);
            self.flush(b, Simple, base);
            return;
        }
        // SAFETY: Each nested branch and loop is closed in reverse opening
        // order. Only the current guard can receive an else or a merge phi.
        // The non-escaping alternative always uses the dominating base.
        unsafe {
            if shape == UniformOuter {
                let group = b.load_workgroup_id();
                nir_push_if(b.nir, b.ieq_imm(b.channel(group, 1), 0));
            }
            if shape == InLoop {
                nir_push_loop(b.nir);
            }
            let other = (shape == PredefinedMerge).then(|| b.iadd_imm(base, 2));
            let guard = nir_push_if(b.nir, test);
            if shape == OtherSide {
                nir_push_else(b.nir, guard);
            }
            if shape == SideEffect {
                side_effect(b, base);
            }
            if shape == Nested {
                nir_push_if(b.nir, b.ieq_imm(base, 0));
            }
            if shape == BarrierInside {
                b.shared_barrier(true);
            }
            if shape == LoopInside {
                nir_push_loop(b.nir);
            }
            let out = matches!(shape, Escape | EscapeThenFlush).then(|| b.iadd_imm(base, 2));
            self.flush(b, shape, base);
            if shape == Multiple {
                self.flush(b, Simple, base);
            }
            if shape == LoopInside {
                pectin_ib_jump(b.nir, Jump::Break);
                nir_pop_loop(b.nir, core::ptr::null_mut());
            }
            if shape == Nested {
                nir_pop_if(b.nir, core::ptr::null_mut());
            }
            if shape == TwoSided {
                nir_push_else(b.nir, guard);
                side_effect(b, base);
            }
            nir_pop_if(b.nir, guard);
            if let Some(other) = other {
                let merged = nir_if_phi(b.nir, other, base);
                b.shared_barrier(true);
                side_effect(b, merged);
            }
            if let Some(out) = out {
                let merged = nir_if_phi(b.nir, out, base);
                if shape == EscapeThenFlush {
                    self.flush(b, Simple, base);
                }
                side_effect(b, merged);
            }
            if shape == InLoop {
                pectin_ib_jump(b.nir, Jump::Break);
                nir_pop_loop(b.nir, core::ptr::null_mut());
            }
            if shape == UniformOuter {
                nir_pop_if(b.nir, core::ptr::null_mut());
            }
        }
    }

    fn shader(&self, shared: u32) -> Fixture {
        let fixture = Fixture::new(c"hoist", false);
        fixture.set_shared(shared);
        let b = fixture.alu();
        // SAFETY: Close all control flow before a trailing return.
        unsafe {
            let test = condition(b, self.kind);
            let base = b.local_index();
            if self.context == PreBarrier {
                b.shared_barrier(true);
            }
            self.guarded(b, test, base, self.shape);
            if self.shape == Repeated {
                self.guarded(b, test, base, SideEffect);
            }
            match self.context {
                PostBarrier => b.shared_barrier(true),
                PostMemory => side_effect(b, b.imm_int(4)),
                PostReturn => pectin_ib_jump(b.nir, Jump::Return),
                NextFlush => self.flush(b, Simple, base),
                NextGuard => self.guarded(b, test, base, Simple),
                End | PreBarrier => {}
            }
        }
        fixture
    }

    fn compare(&self, shared: u32) -> usize {
        let original = self.shader(shared);
        let port = original.duplicate();
        // SAFETY: Both owned clones have distinct storage and identical
        // live five-source stores. No handle survives cleanup.
        unsafe {
            hoist(
                original.shader(Some(c"before imageblock hoisting")),
                false,
                shared,
                &self.local,
            );
            hoist(port.shader(None), true, shared, &self.local);
        }
        original.shader(Some(c"reference imageblock hoisting"));
        port.shader(Some(c"Rust imageblock hoisting"));
        let kind = self.kind as u8;
        let shape = self.shape as u8;
        let context = self.context as u8;
        if matches!(self.shape, Escape | EscapeThenFlush | PredefinedMerge) {
            for fixture in [&original, &port] {
                if merge_sources(fixture) != (2, 2) {
                    eprintln!(
                        "invalid imageblock merge kind={kind} shape={shape} context={context}"
                    );
                    std::process::exit(1);
                }
            }
        }
        let (left, right) = (original.shared(), port.shared());
        let a = original.serialize(None);
        let b = port.serialize(None);
        if a != b || left != right {
            let [x, y, z] = self.local;
            eprintln!(
                "hoist mismatch kind={kind} shape={shape} context={context} local={x}x{y}x{z} shared={left}/{right} bytes={}/{}",
                a.len(),
                b.len()
            );
            std::process::exit(1);
        }
        a.len()
    }
}

pub(super) fn run(device: OfflineDevice) -> i32 {
    let conditions = [
        Index, Reverse, NotEqual, Invert, LocalX, LocalY, XyOr, YxOr, XyzOr, ZyxOr, Scaled,
        ReverseMul, ScaleZero, Scale65, Shift, Shift7, XyAnd, YxNe, SameAxis, Swizzle, Cast8,
        Cast16, Deep, Nonzero, Uniform,
    ];
    let shapes = [
        Simple,
        OtherSide,
        TwoSided,
        SideEffect,
        Escape,
        Nested,
        UniformOuter,
        BarrierInside,
        Multiple,
        Indirect,
        IndirectInside,
        Parallel,
        InLoop,
        LoopInside,
        Repeated,
        Unguarded,
        EscapeThenFlush,
        PredefinedMerge,
    ];
    let contexts = [
        End,
        PreBarrier,
        PostBarrier,
        PostMemory,
        PostReturn,
        NextGuard,
        NextFlush,
    ];
    // The adapter's independent PIPE_FORMAT_R16G16B16A16_FLOAT.
    let format = MESA_SLICE_FORMATS[11];
    let mut cases = 0;
    let mut bytes = 0;
    for local in [[32, 1, 1], [16, 16, 1], [8, 4, 2]] {
        for kind in conditions {
            for shape in shapes {
                for context in contexts {
                    let probe = Probe {
                        kind,
                        shape,
                        context,
                        local,
                        format,
                    };
                    bytes += probe.compare(256 + cases % 16);
                    cases += 1;
                }
            }
        }
    }
    drop(device);
    println!("Imageblock hoisting matched {cases} shaders ({bytes} bytes)");
    0
}
