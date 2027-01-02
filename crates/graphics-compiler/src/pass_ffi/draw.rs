//! Draw bindings are live only for the current variant under the compiler lock.
//! Rust updates the retained draw tables with the BO and offset of a newly
//! mapped upload before the next binding can reuse the arena.

pub(super) mod state;

use super::{
    BUFFERS, Buffer, Textures, VertexLayout, bind_vertices, bindings, render_param_bytes,
    upload_len, write_render_params,
};
use super::{finish, wrappers::Wrappers};
use crate::compiler_ffi::{calloc, free, startup};
use crate::render::draw::{self, Batch, Budget, Error, Step};
use crate::render::stage::{Samplers, VariantKey};
use crate::render::{DrawTarget, Primitive, VertexStatus};
use crate::render_ffi::{PipelineStorage, VariantStorage, variants};
use crate::resources;
use crate::shadow::JobView;
use crate::shadow_ffi::{acquisition::Job, active};
use crate::texture::tmu::Stage;
use core::ffi::{CStr, c_char, c_int, c_void};
use core::mem::MaybeUninit;
use core::ptr::{self, NonNull};
use pectin_graphics_layout::transfer::Buffer as Bo;
use pectin_graphics_v3d::compiler as v3d;
use state::{Frame, Inputs};
use std::io::Write;

type Buffers = [MaybeUninit<Buffer>; BUFFERS];

const UBO_COUNT: usize = 96;
const PARAM_UBO: usize = 31;

#[cfg(native_mfcs_test)]
static LAST_STRIDE: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

#[cfg(native_mfcs_test)]
pub(crate) fn last_stride() -> u32 {
    LAST_STRIDE.load(core::sync::atomic::Ordering::Relaxed)
}

// One stack allocation per call. Variant preparation writes all three
// outputs before selecting an entry. The locked subdraw then fills its
// tables and releases them before preparing another stencil step.
struct Scratch {
    key: MaybeUninit<VariantKey>,
    samplers: MaybeUninit<Samplers>,
    primitive: MaybeUninit<Primitive>,
    selected: *mut c_void,
    ubos: *mut [*mut Bo; UBO_COUNT],
    offsets: *mut [u32; UBO_COUNT],
    used: *mut *mut Bo,
    upload: *mut Bo,
    upload_offset: u32,
    targets: [DrawTarget; 8],
}

// A split replaces the job in place. Retain its address, never a borrow,
// between the initial preflight, texture copies and final admission.
struct Recording {
    source: *const state::Draw,
    draw: *mut v3d::Draw,
    name: *const c_char,
    error: *mut c_char,
    size: usize,
    pipeline: *mut c_void,
    state: *const state::State,
    stencil: *mut state::State,
    pass: *mut super::Record,
}

impl Recording {
    /// # Safety
    /// Hold the compiler lock with a live pass. The job can be replaced
    /// in place across a split, so reacquire its address at each use.
    unsafe fn job(&self) -> *mut c_void {
        // SAFETY: The compiler retains the pass at its original address.
        unsafe { (&raw mut (*self.pass).job).cast() }
    }
}

// Constructed only by encode. No descriptor borrow crosses a variant
// acquisition, subdraw boundary or call to finish.
struct Encoder<'a> {
    scratch: *mut Scratch,
    recording: Recording,
    copies: Job<'a>,
}

impl Encoder<'_> {
    fn buffers(&self) -> (u32, u32) {
        // SAFETY: Both preflights run under the lock after vertex binding,
        // with the pipeline and active buffers retained by this pass.
        unsafe { v3d::draw_buffer_counts(self.recording.job(), self.recording.draw.cast()) }
    }

    fn variant(&self) -> *const VariantStorage {
        // SAFETY: The scratch record stays at its initial stack address.
        // Only a successful selection permits dereferencing this pointer.
        unsafe { (*self.scratch).selected.cast() }
    }

    fn budget(&self) -> Budget {
        let variant = self.variant();
        let pass = self.recording.pass;
        // SAFETY: Both counts are sampled after selection under the lock.
        let mut budget = unsafe {
            Budget {
                draws: v3d::job_draw_count(self.recording.job()),
                units: (*variant).nunits,
                ..Budget::default()
            }
        };
        if budget.draws == 0 {
            return budget;
        }
        let mut copies = [MaybeUninit::uninit(); 32];
        // SAFETY: No pass split can invalidate the retained prefix here.
        budget.shadows = unsafe { self.copies.views(&mut copies) };
        // SAFETY: The locked pass owns both attachment slots, including
        // the null buffer of a transient depth or stencil aspect.
        unsafe {
            budget.transient_depth = (*pass).has_depth && (*pass).zs[0].surf.bo.is_null();
            budget.transient_stencil = (*pass).has_stencil && (*pass).zs[1].surf.bo.is_null();
        }
        (budget.buffers, budget.new_buffers) = self.buffers();
        budget.new_copies = if budget.shadows == 0 || budget.units == 0 {
            budget.units
        } else {
            let mut units = [JobView::default(); 32];
            let units = &mut units[..budget.units as usize];
            for (i, view) in units.iter_mut().enumerate() {
                // SAFETY: The active units reference initialized handles.
                // Only nonzero handles supply complete texture descriptors.
                unsafe {
                    let slot = (*variant).units[i].texture as usize;
                    let texture = &(*self.recording.state).fs.textures[slot];
                    if (*texture.as_ptr()).handle != 0 {
                        *view = JobView::new(texture.assume_init_ref(), 0);
                    }
                }
            }
            // SAFETY: The shadow snapshot initialized exactly this prefix.
            JobView::budget(unsafe { active(&copies, budget.shadows) }, units)
        };
        budget
    }

    fn texture(&self, inputs: &Inputs, index: u32) -> bool {
        // SAFETY: BindTexture visits only the selected variant's active
        // units. Their texture indices name initialized handles. A nonzero
        // handle supplies a complete descriptor, and all sampler keys are
        // initialized for this subdraw.
        let (unit, texture, samplers) = unsafe {
            let unit = *inputs.units.add(index as usize);
            let textures = &(*inputs.state).fs.textures;
            let texture = crate::texture_ffi::selected_texture(&textures[unit.texture as usize]);
            (unit, texture, &*inputs.samplers)
        };
        let stage = Stage::Fragment {
            read_only: inputs.fragment_read_only,
        };
        let selected = texture.and_then(|texture| {
            let binding = unit.bind(texture, samplers, stage);
            binding.format().map(|format| (binding, format, texture))
        });
        let Some((binding, format, texture)) = selected else {
            return self.report(Error::TextureChanged(unit.texture));
        };
        if inputs.logging {
            let [sampler, min, mag, s, t, normalized] = unit.sampler_trace(samplers);
            // SAFETY: Log the selected descriptor before shadow acquisition.
            // Texture fields are unsigned ints and sampler fields are ints.
            unsafe {
                (startup::state().log)(
                    c"mfrp:   unit %u: tex %u fmt %u %ux%u pitch %u off %u handle %u, smp %d min %d mag %d addr %d/%d norm %d".as_ptr(),
                    index, u32::from(unit.texture), texture.pixel_format, texture.width,
                    texture.height, texture.pitch, texture.offset, texture.handle,
                    sampler, min, mag, s, t, normalized,
                );
            }
        }
        let effective = binding.effective(texture);
        // SAFETY: This pass still holds the compiler lock. It retains the
        // surface until completion and V3D copies only sampler
        // state. Publish a null surface on failure as in the native path.
        unsafe {
            let surface = self.copies.render(&effective, format);
            (*self.recording.draw).bind_texture(index as usize, surface.cast(), &binding.state);
            !surface.is_null()
        }
    }

    fn report(&self, error: Error) -> bool {
        use crate::compiler_ffi::snprintf;
        let Recording {
            name,
            error: out,
            size,
            ..
        } = self.recording;
        // SAFETY: The draw retains a NUL-terminated pipeline name and a
        // disjoint writable error span through every rejection, including
        // preflight before the global lock. All counts are C unsigned ints.
        unsafe {
            match error {
                Error::Stencil => snprintf(out, size, c"%s: [[stencil]] is supported with passing tests and the operation replace only".as_ptr(), name),
                Error::Format => snprintf(out, size, c"BGR10_XR pipeline and render pass formats must match".as_ptr()),
                Error::Samples { pipeline, pass } => {
                    let suffix = if pipeline == 1 { c"" } else { c"s" };
                    snprintf(out, size, c"%s: pipeline rasterises %u sample%s per pixel, the pass's attachments have %u".as_ptr(),
                        name, pipeline, suffix.as_ptr(), pass)
                }
                Error::Targets { pipeline, pass } => snprintf(out, size, c"%s: pipeline has %u colour attachments, the pass %u".as_ptr(), name, pipeline, pass),
                Error::DrawSize => snprintf(out, size, c"%s: draw too large for one GPU job".as_ptr(), name),
                Error::Buffers(count) => snprintf(out, size, c"%s: one draw references %u buffers; a V3D job takes at most %u".as_ptr(), name, count, draw::MAX_JOB_BUFFERS),
                Error::Parameters => snprintf(out, size, c"%s: out of memory".as_ptr(), name),
                Error::Upload => snprintf(out, size, c"%s: out of upload memory".as_ptr(), name),
                Error::Wrap => snprintf(out, size, c"out of memory".as_ptr()),
                Error::Index => snprintf(out, size, c"%s: index buffer has no GPU memory".as_ptr(), name),
                Error::VertexFull => snprintf(out, size, c"%s: attributes from more than 5 vertex buffers".as_ptr(), name),
                Error::VertexUnbound(slot) => snprintf(out, size, c"%s: vertex buffer %u is not bound".as_ptr(), name, u32::from(slot)),
                Error::TextureChanged(slot) => snprintf(out, size, c"%s: texture %u changed format".as_ptr(), name, u32::from(slot)),
                Error::Encoding => snprintf(out, size, c"%s: draw encoding failed".as_ptr(), name),
            };
        }
        false
    }

    fn upload(&self, bytes: u32) -> Option<NonNull<c_void>> {
        let pass = self.recording.pass;
        // SAFETY: The active pass owns the arena and retains the initialized
        // prefix of mapped BOs through GPU completion.
        let cache = unsafe { self.copies.cache() };
        // SAFETY: No other encoder changes the arena under the lock.
        let (count, used, current) = unsafe {
            let count = (*pass).narena;
            let current = count.checked_sub(1).map(|i| (*pass).arena[i as usize]);
            (count, (*pass).arena_used, current)
        };
        // SAFETY: A retained BO lives until this pass is destroyed.
        let capacity = current.map_or(0, |bo| unsafe { (*bo).size });
        let plan = resources::upload(count, used, capacity, bytes)?;
        let bo = if plan.allocate == 0 {
            current?
        } else {
            let bo = cache.acquire(plan.allocate, true, c"mfrp_upload")?.as_ptr();
            // SAFETY: The plan reserved a free slot. No pass fields have
            // been borrowed across allocation or pool compaction.
            unsafe {
                if (*bo).map.is_null() {
                    return None;
                }
                (*pass).arena[count as usize] = bo;
                (*pass).narena = count + 1;
            }
            bo
        };
        // SAFETY: The plan fits in the exclusively writable mapping. Publish
        // only this upload prefix, preserving mf_bo_wrote's nonzero marker.
        unsafe {
            (*self.scratch).upload = bo;
            (*self.scratch).upload_offset = plan.offset;
            (*pass).arena_used = plan.end;
            (*bo).upload_bytes = plan.end.max(1);
            let dst = (*bo).map.cast::<u8>().add(plan.offset as usize);
            dst.write_bytes(0, (plan.end - plan.offset) as usize);
            NonNull::new(dst.cast())
        }
    }

    fn bind(&self, bytes: Option<u32>, publish: impl FnOnce(*mut c_void) -> bool) -> bool {
        let Some(bytes) = bytes else {
            return publish(ptr::null_mut());
        };
        self.upload(bytes).is_some_and(|dst| publish(dst.as_ptr()))
    }

    fn trace(&self, p: &Inputs) {
        // SAFETY: The selected pipeline retains a terminated name under
        // the compiler lock. Preserve its bytes without a UTF-8 conversion.
        let name = unsafe { CStr::from_ptr(p.name).to_bytes() };
        draw::trace(|dst| {
            if draw::trace_size(p.width, p.height) {
                // SAFETY: The pipeline has a zero-initialized attribute
                // table even without an active first vertex layout.
                let (index, stride, vertices, indexed, primitive) = unsafe {
                    let index = if p.attributes != 0 {
                        (*p.indices)[0]
                    } else {
                        0
                    };
                    let layout = (*p.layouts)[usize::from(index)].as_ptr();
                    (
                        index,
                        (*layout).stride,
                        (*p.draw).vertex_count,
                        (*p.draw).indexed,
                        (*p.draw).primitive,
                    )
                };
                write!(
                    dst,
                    "V{vertices}/i{indexed}/p{primitive}/f{}/a{index},{},{stride},{}/",
                    u8::from(p.fixed),
                    p.first_offset,
                    p.first_components
                )?;
                dst.write_all(name)?;
                write!(dst, "/q{}", p.instructions)
            } else {
                dst.write_all(b"N")?;
                dst.write_all(name)?;
                write!(dst, "/i{}", p.instructions)
            }
        });
        let modes = draw::trace_bindings(p.fragment_textures, p.raster, |slot| {
            // SAFETY: Only selected handles and bound dimensions are read.
            unsafe {
                let t = (*p.state).fs.textures[slot].as_ptr();
                ((*t).handle != 0).then(|| ((*t).width, (*t).height))
            }
        });
        for (slot, mode) in modes.into_iter().enumerate() {
            if mode == 0 {
                continue;
            }
            draw::trace(|dst| {
                // SAFETY: Only a bound, selected texture can have a mode.
                // The current pass retains its optional first target.
                let (handle, offset, generation, format, width, height, target) = unsafe {
                    let t = (*p.state).fs.textures[slot].as_ptr();
                    let bo = *p.target;
                    (
                        (*t).handle,
                        (*t).offset,
                        (*t).generation,
                        (*t).pixel_format,
                        (*t).width,
                        (*t).height,
                        if bo.is_null() { 0 } else { (*bo).handle },
                    )
                };
                write!(
                    dst,
                    "B{handle}.{offset}/g{generation}/f{format}/{width}x{height}/s{slot}/{}/h{target}/",
                    char::from(mode)
                )?;
                dst.write_all(name)
            });
        }
    }

    fn parameters(&self, p: &Inputs) -> bool {
        if p.tracing {
            self.trace(p);
        }

        let ctx = self.scratch;
        // SAFETY: Both tables are LP64 arrays with zero as the unbound
        // value. Finish frees both allocations, even on partial failure.
        let tables = unsafe {
            (*ctx).used = ptr::null_mut();
            (*ctx).ubos = calloc(UBO_COUNT, size_of::<*mut Bo>()).cast();
            (*ctx).offsets = calloc(UBO_COUNT, size_of::<u32>()).cast();
            !(*ctx).ubos.is_null() && !(*ctx).offsets.is_null()
        };
        // Attempt the upload even if either table allocation failed.
        let block = self.upload(render_param_bytes(p.mip_used));
        let Some(block) = block.filter(|_| tables) else {
            return self.report(Error::Parameters);
        };
        // SAFETY: The upload covers the exact mask and is word aligned. The
        // immutable slots meet write_render_params' initialization contract.
        // Publish the mapping to the tables only after the write completes.
        unsafe {
            write_render_params(
                block.as_ptr().cast(),
                (*p.draw).base_vertex,
                p.mip_used,
                &(*p.state).vs.textures,
                &(*p.state).fs.textures,
            );
            (*(*ctx).ubos)[PARAM_UBO] = (*ctx).upload;
            (*(*ctx).offsets)[PARAM_UBO] = (*ctx).upload_offset;
            let draw = self.recording.draw;
            draw.write(v3d::Draw::default());
            (*draw).set_pipeline(&raw const (*self.variant()).program);
            (*draw).ubos = (*ctx).ubos.cast();
            (*draw).ubo_offsets = (*ctx).offsets.cast();
            (*draw).ubo_count = UBO_COUNT as u32;
        }
        true
    }

    fn stage(&self, p: &Inputs, wrappers: &Wrappers, vertex: bool) -> bool {
        // SAFETY: Lend only the descriptors of this stage. Read the shared
        // zero binding again after vertex uploads may have created it.
        let (buffers, textures, has_zero) = unsafe {
            let stage = if vertex {
                &(*p.state).vs
            } else {
                &(*p.state).fs
            };
            (
                &stage.buffers,
                &stage.textures,
                !(*self.recording.pass).zero_bo.is_null(),
            )
        };
        let stage = bindings::Stage {
            buffers: if vertex {
                p.vertex_buffers
            } else {
                p.fragment_buffers
            },
            textures: if vertex {
                p.vertex_textures
            } else {
                p.fragment_textures
            },
            vertex,
            read_only: if vertex {
                p.vertex_read_only
            } else {
                p.fragment_read_only
            },
            has_zero,
        };
        let ctx = self.scratch;
        let pass = self.recording.pass;
        let status = stage.bind(
            // SAFETY: Only selected buffers need the pointer and active length.
            |slot| unsafe { upload_len(&buffers[slot]) }.unwrap_or(0),
            // SAFETY: Only selected buffers without an upload need a handle.
            |slot| unsafe { (*buffers[slot].as_ptr()).handle != 0 },
            |slot| {
                let t = &textures[slot];
                // SAFETY: Only selected slots need an initialized handle.
                if unsafe { (*t.as_ptr()).handle } == 0 {
                    return None;
                }
                // SAFETY: Bound descriptors supply all the texture span inputs.
                let t = unsafe { t.assume_init_ref() };
                Some(bindings::TextureFlags {
                    clean: t.gpu_clean != 0,
                    owned: t.owned_bo != 0,
                    span: t.source_span(),
                })
            },
            |binding, bytes, span| {
                self.bind(bytes, |dst| {
                    let slot = binding.slot as usize;
                    // SAFETY: Only bound slots supply BO metadata. The
                    // selected texture already passed the span query above.
                    let bo = unsafe {
                        match binding.source {
                            bindings::Source::Buffer => {
                                wrappers.buffer(buffers[slot].as_ptr(), binding.shared_read)
                            }
                            bindings::Source::Texture => wrappers.texture(
                                textures[slot].assume_init_ref(),
                                span,
                                binding.no_sync,
                                binding.shared_read,
                                binding.binning,
                            ),
                            _ => ptr::null_mut(),
                        }
                    };
                    let index = binding.index as usize;
                    // SAFETY: Only upload and allocate-zero consume dst,
                    // which owns the exact requested prefix disjoint from
                    // the source. Publish a failed wrapper before returning.
                    unsafe {
                        let target = &mut (*(*ctx).ubos)[index];
                        let offset = &mut (*(*ctx).offsets)[index];
                        match binding.source {
                            bindings::Source::Upload => {
                                *target = (*ctx).upload;
                                *offset = (*ctx).upload_offset;
                                let b = buffers[slot].as_ptr();
                                ptr::copy_nonoverlapping(
                                    (*b).bytes.cast::<MaybeUninit<u8>>(),
                                    dst.cast(),
                                    (*b).bytes_len as usize,
                                );
                            }
                            bindings::Source::Buffer => {
                                *target = bo;
                                *offset = (*buffers[slot].as_ptr()).offset;
                                return !bo.is_null();
                            }
                            bindings::Source::Texture => {
                                *target = bo;
                                *offset = (*textures[slot].as_ptr()).offset;
                                return !bo.is_null();
                            }
                            bindings::Source::AllocateZero | bindings::Source::Zero => {
                                if matches!(binding.source, bindings::Source::AllocateZero) {
                                    (*pass).zero_bo = (*ctx).upload;
                                    (*pass).zero_off = (*ctx).upload_offset;
                                    dst.cast::<u8>()
                                        .write_bytes(0, bytes.expect("zero allocation") as usize);
                                }
                                *target = (*pass).zero_bo;
                                *offset = (*pass).zero_off;
                            }
                        }
                    }
                    true
                })
            },
        );
        match status {
            bindings::Status::Ready => true,
            bindings::Status::UploadFailed => self.report(Error::Upload),
            bindings::Status::WrapFailed => self.report(Error::Wrap),
        }
    }

    fn used(&self, p: &Inputs, wrappers: &Wrappers, read_only: bool) -> bool {
        // SAFETY: Only stages that read GPU addresses require this count.
        let count = unsafe { (*p.state).used_count };
        if count == 0 {
            return true;
        }
        // SAFETY: The scratch record retains the allocation until Finish even
        // if only a prefix can be filled. The descriptor list is disjoint.
        let slots = unsafe {
            let slots = calloc(count as usize, size_of::<*mut Bo>()).cast::<*mut Bo>();
            (*self.scratch).used = slots;
            slots
        };
        if slots.is_null() {
            return self.report(Error::Wrap);
        }
        for index in 0..count as usize {
            // SAFETY: The active list and the new table each cover count
            // entries. Wrapping only touches this pass's separate BO list.
            let bo = unsafe {
                let bo = wrappers.buffer((*p.state).used.add(index), read_only);
                slots.add(index).write(bo);
                bo
            };
            if bo.is_null() {
                return self.report(Error::Wrap);
            }
        }
        // SAFETY: All slots have been filled and remain live through Finish.
        unsafe {
            (*self.recording.draw).used = slots;
            (*self.recording.draw).used_count = count;
        }
        true
    }

    fn vertices(&self, p: &Inputs, wrappers: &Wrappers) -> bool {
        // SAFETY: Indexed draws supply the index descriptor and its handle.
        // A wrapper allocation failure leaves a null BO for encoding.
        let index = if unsafe { (*p.draw).indexed != 0 } {
            // SAFETY: Check the handle before borrowing any other fields.
            let buffer = unsafe { (*p.draw).index.as_ptr() };
            // SAFETY: The selected descriptor supplies an initialized handle.
            if unsafe { (*buffer).handle == 0 } {
                return self.report(Error::Index);
            }
            // SAFETY: This is a bound, read-only client index buffer.
            unsafe { wrappers.buffer(buffer, true) }
        } else {
            ptr::null_mut()
        };
        // Publish the index and raster state in order before the
        // first attribute binding, including on a later upload failure.
        let draw = self.recording.draw;
        let ctx = self.scratch;
        // SAFETY: The indexed path verified the buffer above. The primitive
        // is private to this successfully prepared subdraw.
        unsafe {
            let raster = p.raster();
            if (*p.draw).indexed != 0 {
                let descriptor = (*p.draw).index.as_ptr();
                (*draw).index_bo = index;
                (*draw).index_offset = (*descriptor).offset;
                (*draw).index_buffer_size = (*descriptor).size;
                (*draw).primitive_restart = (*ctx).primitive.assume_init_ref().restart;
            }
            (*draw).cull_mode = raster.cull_mode;
            (*draw).front_ccw = raster.front_ccw;
            (*draw).provoking_first = raster.provoking_first;
            (*draw).wireframe = raster.wireframe;
            (*draw).wirepoints = raster.wirepoints;
            (*draw).index_type = raster.index_type;
        }
        let bind = |buffer, slot, stride, bytes: u32| {
            self.bind((bytes != 0).then_some(bytes), |dst| {
                // SAFETY: Selected buffers supply either their upload bytes
                // or their wrapper fields. Mappings are separate from the
                // input bytes. No wrapper or upload can move these slots.
                unsafe {
                    let source = (*p.state).vs.buffers[buffer as usize].as_ptr();
                    let (bo, offset) = if dst.is_null() {
                        (wrappers.buffer(source, true), (*source).offset)
                    } else {
                        ptr::copy_nonoverlapping(
                            (*source).bytes.cast::<MaybeUninit<u8>>(),
                            dst.cast(),
                            bytes as usize,
                        );
                        ((*ctx).upload, (*ctx).upload_offset)
                    };
                    let binding = v3d::VertexBuffer { bo, offset, stride };
                    if slot == 0 {
                        (*draw).vb = binding;
                        #[cfg(native_mfcs_test)]
                        LAST_STRIDE.store(stride, core::sync::atomic::Ordering::Relaxed);
                    } else {
                        (*draw).extra_vbs[slot as usize - 1] = binding;
                    }
                }
                true
            })
        };
        // SAFETY: Selected layouts and buffers supply the fields read by
        // bind_vertices. Even on failure publish the completed prefix.
        let slots = unsafe {
            let slots = bind_vertices(
                p.attributes,
                &*p.indices,
                &*p.layouts,
                &(*p.state).vs.buffers,
                bind,
            );
            let pipeline = self.recording.pipeline.cast::<PipelineStorage>();
            for i in 0..usize::from(slots.count) {
                (*draw).attr_vb[i] = slots.slots[i];
                (*draw).attr_divisor[i] = slots.divisors[i];
                (*draw).attr_offsets[i] = (*pipeline).attr_off[i];
                (*draw).attr_type[i] = (*pipeline).attr_type[i];
            }
            slots
        };
        match slots.status {
            VertexStatus::Ready => true,
            VertexStatus::Full => self.report(Error::VertexFull),
            VertexStatus::Unbound => self.report(Error::VertexUnbound(slots.buffer)),
            VertexStatus::UploadFailed => self.report(Error::Upload),
        }
    }
}

/// # Safety
/// Supply a live pass and pipeline, immutable state and selected resource
/// bindings through this synchronous draw. Keep buffers and vertex uploads
/// live through completion, including across job splits. The source draw is
/// needed only with a valid pass and pipeline. The error span is disjoint
/// from all inputs and writable for size bytes.
// SAFETY: Sole implementation of the Metal draw entry declared in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_draw(
    pass: *mut super::Record,
    state: *const state::State,
    source: *const state::Draw,
    error: *mut c_char,
    size: usize,
) -> c_int {
    // SAFETY: Metal retains the inputs and writable error span for the call.
    unsafe { encode(pass, state, source, error.cast(), size) }.into()
}

/// # Safety
/// Same lifetimes and initialization requirements as mfrp_draw. Every
/// selected texture supplies a handle and, when bound, its full descriptor.
/// Upload sources must not overlap the mapped destination in the arena.
unsafe fn encode(
    pass: *mut super::Record,
    state: *const state::State,
    source: *const state::Draw,
    error: *mut u8,
    size: usize,
) -> bool {
    if size != 0 {
        // SAFETY: The caller lends at least one byte in this case.
        unsafe { *error = 0 };
    }
    // SAFETY: The pipeline slot is present even for incomplete draws.
    let pipeline = unsafe { (*state).pipeline.cast_mut() };
    if pass.is_null() || pipeline.is_null() {
        // SAFETY: Even an incomplete draw supplies a writable error span.
        unsafe { super::report(error, size, format_args!("draw without a pass or pipeline")) };
        return false;
    }
    // SAFETY: The pipeline and diagnostic stay live until translation
    // and any prediction are complete. No stage fields are read before then.
    if !unsafe { variants::ensure(pipeline, error.cast(), size) } {
        return false;
    }
    let p = pipeline.cast::<PipelineStorage>();
    // SAFETY: The pass is retained and translation has published both
    // stages. Sample the atomic flags in the original sequence.
    let mut batch = unsafe {
        use core::sync::atomic::Ordering;
        let attached = (*pass).nrt != 0 && !(*pass).rts[0].surf.bo.is_null();
        let prefix = &(*p).prefix;
        Batch {
            samples: (*p).samples,
            pass_samples: (*pass).samples,
            targets: (*p).nrt,
            layers: (*pass).layers,
            first_attached: attached,
            pass_format: if attached {
                (*pass).rts[0].surf.format
            } else {
                0
            },
            pipeline_format: (*p).rt_fmt[0],
            reads_addresses: [
                prefix.vs.info.reads_addresses(),
                prefix.fs.info.reads_addresses(),
            ],
            vertex_read_only: prefix.vs.read_only.load(Ordering::SeqCst),
            fragment_read_only: prefix.fs.read_only.load(Ordering::SeqCst),
            fixed_position: prefix.fixed,
            stencil: prefix.fs.info.writes_stencil(),
            ..Batch::default()
        }
    };
    // SAFETY: The scratch slots accept null pointers, zeroed targets and
    // private uninitialized outputs. They remain stationary through Finish.
    let mut scratch: Scratch = unsafe { core::mem::zeroed() };
    let mut draw = v3d::Draw::default();
    let mut stencil = MaybeUninit::<state::State>::uninit();
    let mut recording = Recording {
        source,
        draw: &raw mut draw,
        // SAFETY: The translated pipeline owns its terminated name.
        name: unsafe { (*p).prefix.name.as_ptr() },
        error: error.cast(),
        size,
        pipeline,
        state,
        stencil: stencil.as_mut_ptr(),
        pass,
    };
    // SAFETY: The active state slot and stencil storage are private to this draw.
    unsafe { recording.prepare_stencil(&mut batch) };
    let copies = Job::recording(
        crate::compiler_ffi::startup::state().pending.queue,
        recording.pass.cast(),
        recording.error.cast(),
        recording.size,
    );
    let encoder = Encoder {
        scratch: &raw mut scratch,
        recording,
        copies,
    };
    let mut lock = None;
    let mut frame = None;
    let mut tables = false;
    let mut selection = None;
    batch.run(
        // SAFETY: Called only for active stencil output, before a subdraw.
        |step| unsafe { encoder.recording.apply_stencil(step) },
        |step, arg| {
            match step {
                Step::NonEmpty => {
                    let draw = encoder.recording.source;
                    // SAFETY: Read only the source counts, in draw order.
                    return unsafe { (*draw).vertex_count != 0 && (*draw).instance_count != 0 }
                        .into();
                }
                Step::Prepare => {
                    // SAFETY: A nonempty subdraw owns this projection through
                    // variant selection, with no global lock held yet.
                    let draw = unsafe { encoder.selection() };
                    // SAFETY: Both stage views stay live until selection ends.
                    let ok = unsafe { draw.prepare() };
                    selection = Some(draw);
                    return ok.into();
                }
                Step::ValuesVariant | Step::GeneralVariant => {
                    let specialized = matches!(step, Step::ValuesVariant);
                    return selection
                        .as_ref()
                        .is_some_and(|draw| {
                            // SAFETY: Only a successful Prepare reaches selection.
                            unsafe { draw.select(specialized) }
                        })
                        .into();
                }
                Step::Lock => {
                    selection = None;
                    // SAFETY: Selection has released the pipeline mutex.
                    // Every Lock has one Finish on the same thread.
                    lock = Some(unsafe { startup::acquire() });
                    return 1;
                }
                Step::SplitResources | Step::SplitList => {
                    let reason = if matches!(step, Step::SplitResources) {
                        finish::Reason::Resource
                    } else {
                        finish::Reason::List
                    };
                    let r = &encoder.recording;
                    // SAFETY: The draw owns the locked pass and diagnostic.
                    // No job or target borrows survive across the split.
                    return unsafe { finish::split(r.pass.cast(), reason, r.error, r.size) }.into();
                }
                Step::Params => {
                    // Both allocation slots are initialized even on failure.
                    tables = true;
                    frame = Frame::begin(&encoder);
                    return frame.is_some().into();
                }
                Step::Finish => {
                    frame = None;
                    // SAFETY: A missing variant skipped Params entirely.
                    // Otherwise release even partially allocated tables
                    // before recording failure and unlocking below.
                    unsafe {
                        if core::mem::take(&mut tables) {
                            let ctx = encoder.scratch;
                            free((*ctx).ubos.cast());
                            free((*ctx).used.cast());
                            free((*ctx).offsets.cast());
                        }
                        if arg == 0 {
                            (*encoder.recording.pass).failed = true;
                            (startup::state().log)(
                                c"mfrp: draw failed: %s".as_ptr(),
                                encoder.recording.error,
                            );
                        }
                    }
                    drop(lock.take());
                    return 1;
                }
                _ => {}
            }
            if let Some(active) = &mut frame {
                active.step(&encoder, step, arg)
            } else {
                0
            }
        },
        || encoder.budget(),
        |error| {
            encoder.report(error);
        },
    )
}
