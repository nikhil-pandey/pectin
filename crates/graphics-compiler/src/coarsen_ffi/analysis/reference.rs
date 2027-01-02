//! Resource and divergence checks from coarsen_reference.inc and
//! uneven_reference.inc at 05e619e8. Inspect raw texture tags, binding
//! sources and intrinsic names independently of Access and Usage::track.
use super::{CleanupPass, Context, Cursor, Mode, Operand, Usage, operands};
use crate::coarsen_ffi::reference::flow::Barriers;
use crate::nir_ffi;
use crate::sampling_nir::fixture::Fixture;

// SAFETY: These are the same synchronous Mesa cleanup passes used on
// the originally separate reference and production shader clones.
unsafe extern "C" {
    fn pectin_fixture_cleanup(shader: Context, pass: CleanupPass) -> bool;
}

pub(in crate::coarsen_ffi) struct Scan<'a>(&'a Fixture);

impl<'a> Scan<'a> {
    pub(in crate::coarsen_ffi) fn new(owner: &'a Fixture) -> Self {
        Self(owner)
    }

    pub(in crate::coarsen_ffi) fn scan(&self) -> Usage {
        // SAFETY: The fixture retains the template. The probe supplies
        // no threadgroup argument declarations.
        unsafe { super::scan(self.0.shader(None), 0) }
    }

    pub(in crate::coarsen_ffi) fn uneven(&self) -> bool {
        // SAFETY: The production walk makes and releases a private clone.
        unsafe { super::divergence(self.0.shader(None), pectin_fixture_cleanup) }
    }

    pub(in crate::coarsen_ffi) fn reference_scan(&self) -> Usage {
        let mut usage = Usage::default();
        // SAFETY: The fixture holds this template unchanged during both
        // walks. The pipeline's argument mask is empty for these probes.
        unsafe {
            let shader = self.0.shader(None);
            let mut shape = nir_ffi::shared(shader) > 0;
            let mut barriers = Barriers::default();
            for implementation in nir_ffi::functions(shader) {
                let mut cursor = Cursor::new(implementation, Mode::Barriers);
                usage.has_barrier |= cursor.graph().barriers(None, false, false, &mut barriers);
                for input in operands(implementation) {
                    Self::track(&mut usage, &mut shape, input);
                }
            }
            usage.buf_used_mask |= usage.buf_write_mask;
            usage.retile_ok = !shape;
            usage.coarsen_ok = !barriers.bad_jump;
            usage.bar_in_loop = barriers.in_loop;
            usage.bar_if_phi = barriers.bad_jump;
        }
        usage
    }

    unsafe fn track(usage: &mut Usage, shape: &mut bool, operand: Operand<'_>) {
        let inputs = match operand {
            Operand::Texture(texture) => {
                let (op, index, sampler) = texture.binding();
                let bit = 1 << (index & 31);
                if matches!(op, 8 | 11) {
                    usage.tex_query_mask |= bit;
                } else {
                    usage.tex_read_mask |= bit;
                    if !matches!(op, 4 | 5) {
                        // SAFETY: A non-fetch, non-query texture operation
                        // retains its initialized sampler during this walk.
                        usage.smp_mask |= 1 << (unsafe { *sampler } & 31);
                    }
                }
                return;
            }
            Operand::Intrinsic(inputs) => inputs,
        };
        let name = inputs.name();
        let binding = |source| inputs.constant(source).map(|index| 1 << (index & 31));
        match name {
            b"load_ubo" | b"load_ssbo" | b"get_ssbo_size" => {
                usage.buf_used_mask |= binding(0).unwrap_or(u32::MAX);
            }
            b"store_ssbo" | b"ssbo_atomic" | b"ssbo_atomic_swap" => {
                let source = u32::from(name == b"store_ssbo");
                usage.buf_write_mask |= binding(source).unwrap_or(u32::MAX);
            }
            b"image_store" => usage.tex_write_mask |= binding(0).unwrap_or(0),
            b"load_local_invocation_id"
            | b"load_local_invocation_index"
            | b"load_workgroup_id"
            | b"load_num_workgroups"
            | b"load_workgroup_size"
            | b"barrier"
            | b"load_shared"
            | b"store_shared" => *shape = true,
            b"load_subgroup_id"
            | b"load_num_subgroups"
            | b"load_subgroup_invocation"
            | b"load_subgroup_size" => {
                *shape = true;
                usage.has_subgroup = true;
            }
            _ => {
                let name = core::str::from_utf8(name).expect("Mesa intrinsic name");
                if name.contains("shared") {
                    *shape = true;
                }
                if ["subgroup", "quad", "shuffle", "ballot", "vote"]
                    .iter()
                    .any(|needle| name.contains(needle))
                {
                    *shape = true;
                    usage.has_subgroup = true;
                }
            }
        }
    }

    pub(in crate::coarsen_ffi) fn reference_uneven(&self) -> bool {
        use CleanupPass::*;
        // SAFETY: This clone is private through the last native cleanup.
        // Read only divergent_break metadata on the resulting control tree,
        // then discard the whole clone after all graph handles have expired.
        unsafe {
            let shader = nir_ffi::nir_shader_clone(core::ptr::null_mut(), self.0.shader(None));
            let apply = |pass| pectin_fixture_cleanup(shader, pass);
            apply(LowerVarsToSsa);
            loop {
                let mut progress = false;
                for pass in [
                    CopyPropagation,
                    RemovePhis,
                    ConstantFolding,
                    DeadControlFlow,
                    DeadCode,
                ] {
                    progress |= apply(pass);
                }
                if !progress {
                    break;
                }
            }
            apply(ConvertToLcssa);
            apply(DivergenceAnalysis);
            let mut uneven = false;
            for implementation in nir_ffi::functions(shader) {
                let mut cursor = Cursor::new(implementation, Mode::Divergence);
                uneven = uneven || cursor.graph().uneven(None, false);
            }
            nir_ffi::ralloc_free(shader);
            uneven
        }
    }
}
