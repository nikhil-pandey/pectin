//! Compare full shader control flow and shared mailbox layout before
//! coarsening. Independently inspect the first merge phi in escaping cases.
use super::{Alu, Def, OfflineDevice, Ptr};
use crate::coarsen_ffi::passes::workload::hoist;
use crate::sampling_nir::{Pred, fixture::*};

// SAFETY: The adapter walks the first leading phi and counts the block's
// predecessors and the incoming edges with live SSA values.
unsafe extern "C" {
    fn pectin_fixture_merge_sources(builder: Ptr, predecessors: &mut u32) -> u32;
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
    // SAFETY: The compute builder owns these system values. Each scalar
    // comparison and cast takes 32-bit inputs belonging to this shader.
    unsafe {
        let tid = pectin_fixture_local_index(b.nir);
        let lid = pectin_fixture_local_id(b.nir);
        let x = b.channel(lid, 0);
        let y = b.channel(lid, 1);
        let z = b.channel(lid, 2);
        let value = match kind {
            Index => tid,
            Reverse => return pectin_fixture_eq(b.nir, b.imm_int(0), tid),
            NotEqual => return pectin_fixture_ne_zero(b.nir, tid),
            Invert => return b.inot(pectin_fixture_ne_zero(b.nir, tid)),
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
            XyAnd => return b.iand(b.ieq_imm(x, 0), b.inot(pectin_fixture_ne_zero(b.nir, y))),
            YxNe => {
                return b.ior(
                    pectin_fixture_ne_zero(b.nir, y),
                    pectin_fixture_ne_zero(b.nir, x),
                );
            }
            SameAxis => return b.iand(b.ieq_imm(x, 0), b.ieq_imm(x, 0)),
            Swizzle => b.channel(b.vec4(z, x, tid, y), 2),
            Cast8 => pectin_fixture_u8_to_u32(b.nir, tid),
            Cast16 => pectin_fixture_i16_to_i32(b.nir, b.bit_or(x, y)),
            Deep => (0..14).fold(tid, |value, _| b.mov(value)),
            Nonzero => return b.ieq_imm(tid, 1),
            Uniform => b.channel(pectin_fixture_group_id(b.nir), 0),
        };
        b.ieq_imm(value, 0)
    }
}

fn side_effect<'a>(b: Alu<'a>, value: Def<'a>) {
    // SAFETY: Both inputs are 32-bit scalars. Offset zero is word aligned.
    unsafe { pectin_fixture_store_shared(b.nir, value, b.imm_int(0)) }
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
        // SAFETY: All five inputs to the subpass store are emitted in this
        // shader. The destination and origin are four-component vectors.
        unsafe {
            if shape == IndirectInside {
                slot = pectin_fixture_local_index(b.nir);
            }
            let wg = pectin_fixture_group_id(b.nir);
            let dst = b.vec4(
                b.channel(wg, 0),
                b.channel(wg, 1),
                b.imm_int(8),
                b.imm_int(5),
            );
            pectin_fixture_imageblock_store(
                b.nir,
                slot,
                dst,
                b.imm_int(4),
                b.imm_ivec4(2, 3, 0, 0),
                b.imm_int(1),
                self.format,
                shape == Parallel,
            );
        }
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
                let group = pectin_fixture_group_id(b.nir);
                (b.ops.push_if)(b.nir, b.ieq_imm(b.channel(group, 1), 0));
            }
            if shape == InLoop {
                pectin_fixture_push_loop(b.nir);
            }
            let other = (shape == PredefinedMerge).then(|| b.iadd_imm(base, 2));
            let guard = (b.ops.push_if)(b.nir, test);
            if shape == OtherSide {
                pectin_fixture_push_else(b.nir, guard);
            }
            if shape == SideEffect {
                side_effect(b, base);
            }
            if shape == Nested {
                (b.ops.push_if)(b.nir, b.ieq_imm(base, 0));
            }
            if shape == BarrierInside {
                pectin_fixture_barrier(b.nir);
            }
            if shape == LoopInside {
                pectin_fixture_push_loop(b.nir);
            }
            let out = matches!(shape, Escape | EscapeThenFlush).then(|| b.iadd_imm(base, 2));
            self.flush(b, shape, base);
            if shape == Multiple {
                self.flush(b, Simple, base);
            }
            if shape == LoopInside {
                pectin_fixture_break(b.nir);
                pectin_fixture_pop_loop(b.nir);
            }
            if shape == Nested {
                pectin_fixture_pop_if(b.nir, core::ptr::null_mut());
            }
            if shape == TwoSided {
                pectin_fixture_push_else(b.nir, guard);
                side_effect(b, base);
            }
            pectin_fixture_pop_if(b.nir, guard);
            if let Some(other) = other {
                let merged = pectin_fixture_phi(b.nir, other, base);
                pectin_fixture_barrier(b.nir);
                side_effect(b, merged);
            }
            if let Some(out) = out {
                let merged = pectin_fixture_phi(b.nir, out, base);
                if shape == EscapeThenFlush {
                    self.flush(b, Simple, base);
                }
                side_effect(b, merged);
            }
            if shape == InLoop {
                pectin_fixture_break(b.nir);
                pectin_fixture_pop_loop(b.nir);
            }
            if shape == UniformOuter {
                pectin_fixture_pop_if(b.nir, core::ptr::null_mut());
            }
        }
    }

    fn shader(&self, shared: u32) -> Fixture {
        let fixture = Fixture::new(c"hoist", false);
        let b = fixture.alu();
        // SAFETY: Set the initial size on a fresh compute shader. All
        // control flow is closed before any trailing operation or return.
        unsafe {
            pectin_fixture_shared(b.nir, shared);
            let test = condition(b, self.kind);
            let base = pectin_fixture_local_index(b.nir);
            if self.context == PreBarrier {
                pectin_fixture_barrier(b.nir);
            }
            self.guarded(b, test, base, self.shape);
            if self.shape == Repeated {
                self.guarded(b, test, base, SideEffect);
            }
            match self.context {
                PostBarrier => pectin_fixture_barrier(b.nir),
                PostMemory => side_effect(b, b.imm_int(4)),
                PostReturn => pectin_fixture_return(b.nir),
                NextFlush => self.flush(b, Simple, base),
                NextGuard => self.guarded(b, test, base, Simple),
                End | PreBarrier => {}
            }
        }
        fixture
    }

    fn compare(&self, shared: u32) -> usize {
        let original = self.shader(shared);
        // SAFETY: No borrows of individual instructions remain. Clone the
        // entire input before validating or transforming either copy.
        let port = unsafe { pectin_fixture_clone(original.nir) };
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
                let mut predecessors = 0;
                // SAFETY: This only reads the validated shader's first phi.
                let live = unsafe { pectin_fixture_merge_sources(fixture.nir, &mut predecessors) };
                if predecessors != 2 || live != 2 {
                    eprintln!(
                        "invalid imageblock merge kind={kind} shape={shape} context={context}"
                    );
                    std::process::exit(1);
                }
            }
        }
        // SAFETY: Both fixture builders still own their shaders.
        let (left, right) = unsafe {
            (
                pectin_fixture_shared_size(original.nir),
                pectin_fixture_shared_size(port.nir),
            )
        };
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
    // SAFETY: The adapter's independently named format table supplies
    // PIPE_FORMAT_R16G16B16A16_FLOAT, with its extent checked at compile time.
    let format = unsafe { pectin_fixture_slices(&mut [0; 16]) }[11];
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
