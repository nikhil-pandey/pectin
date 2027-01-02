//! Draw bindings are live only for the current variant under the compiler lock.
//! Rust updates the retained draw tables with the BO and offset of a newly
//! mapped upload before the next binding can reuse the arena.

pub(super) mod state;

use super::{
    BUFFERS, Buffer, Textures, VertexLayout, VertexSlots, bind_vertices, bindings,
    render_param_bytes, upload_len, write_render_params,
};
use super::{finish, wrappers::Wrappers};
use crate::render::draw::{self, Batch, Budget, Error, Step};
use crate::render::{DrawTarget, VertexStatus, raster};
use crate::render_ffi::variants;
use crate::resources::{self, FixedLayout};
use crate::shadow::JobView;
use crate::shadow_ffi::{acquisition::Job, active};
use crate::texture::tmu::{Binding, Stage, Unit};
use core::ffi::{CStr, c_char, c_void};
use core::mem::{MaybeUninit, offset_of};
use core::ptr::{self, NonNull};
use pectin_graphics_layout::transfer::Buffer as Bo;
use pectin_graphics_v3d::compiler as v3d;
use state::{Frame, Inputs};
use std::io::Write;

type Buffers = [MaybeUninit<Buffer>; BUFFERS];

#[repr(C)]
struct Limits {
    state: *const state::State,
    units: *const Unit,
    depth: *const Bo,
    stencil: *const Bo,
    draws: u32,
    count: u32,
    has_depth: bool,
    has_stencil: bool,
}

#[repr(C)]
struct Tables {
    buffers: *mut [*mut Bo; 96],
    offsets: *mut [u32; 96],
    upload: *const *mut Bo,
    upload_offset: *const u32,
    zero: *mut *mut Bo,
    zero_offset: *mut u32,
    vertex: *mut v3d::VertexBuffer,
    extra: *mut [v3d::VertexBuffer; 4],
    last_stride: *mut u32,
}

const _: () = {
    assert!(size_of::<Limits>() == 48 && align_of::<Limits>() == 8);
    assert!(offset_of!(Limits, state) == 0 && offset_of!(Limits, units) == 8);
    assert!(offset_of!(Limits, depth) == 16 && offset_of!(Limits, stencil) == 24);
    assert!(offset_of!(Limits, draws) == 32 && offset_of!(Limits, count) == 36);
    assert!(offset_of!(Limits, has_depth) == 40 && offset_of!(Limits, has_stencil) == 41);
    assert!(size_of::<Tables>() == 72 && align_of::<Tables>() == 8);
    assert!(offset_of!(Tables, buffers) == 0 && offset_of!(Tables, offsets) == 8);
    assert!(offset_of!(Tables, upload) == 16 && offset_of!(Tables, upload_offset) == 24);
    assert!(offset_of!(Tables, zero) == 32 && offset_of!(Tables, zero_offset) == 40);
    assert!(offset_of!(Tables, vertex) == 48 && offset_of!(Tables, extra) == 56);
    assert!(offset_of!(Tables, last_stride) == 64);
};

#[repr(C)]
struct Arena {
    buffers: *mut [*mut Bo; 64],
    count: *mut u32,
    used: *mut u32,
    upload: *mut *mut Bo,
    offset: *mut u32,
}

const _: () = {
    assert!(size_of::<Arena>() == 40 && align_of::<Arena>() == 8);
    assert!(offset_of!(Arena, buffers) == 0 && offset_of!(Arena, count) == 8);
    assert!(offset_of!(Arena, used) == 16 && offset_of!(Arena, upload) == 24);
    assert!(offset_of!(Arena, offset) == 32);
};

// A split replaces the job in place. Retain its address, never a borrow,
// between the initial preflight, texture copies and final admission.
#[repr(C)]
struct Recording {
    source: *const state::Draw,
    job: *mut c_void,
    draw: *const c_void,
    jobs: *const u32,
    name: *const c_char,
    error: *mut c_char,
    size: usize,
    pipeline: *mut c_void,
    scratch: *mut c_void,
    state: *mut *const state::State,
    stencil: *mut state::State,
    failed: *mut bool,
    writes: *mut bool,
}

const _: () = {
    assert!(size_of::<Recording>() == 104 && align_of::<Recording>() == 8);
    assert!(offset_of!(Recording, source) == 0 && offset_of!(Recording, job) == 8);
    assert!(offset_of!(Recording, draw) == 16 && offset_of!(Recording, jobs) == 24);
    assert!(offset_of!(Recording, name) == 32 && offset_of!(Recording, error) == 40);
    assert!(offset_of!(Recording, size) == 48 && offset_of!(Recording, pipeline) == 56);
    assert!(offset_of!(Recording, scratch) == 64 && offset_of!(Recording, state) == 72);
    assert!(offset_of!(Recording, stencil) == 80 && offset_of!(Recording, failed) == 88);
    assert!(offset_of!(Recording, writes) == 96);
};

#[repr(C)]
struct Ops {
    batch: unsafe extern "C" fn(*const c_void) -> Batch,
    perform: unsafe extern "C" fn(*mut c_void, Step, u32) -> u32,
    limits: unsafe extern "C" fn(*mut c_void) -> Limits,
    inputs: unsafe extern "C" fn(*mut c_void, bool) -> Inputs,
    tables: unsafe extern "C" fn(*mut c_void) -> bool,
    arena: unsafe extern "C" fn(*mut c_void) -> Arena,
    attach: unsafe extern "C" fn(*mut c_void),
    bindings: unsafe extern "C" fn(*mut c_void) -> Tables,
    targets: unsafe extern "C" fn(*mut c_void, &[DrawTarget; 8], Option<&[u8; 256]>) -> u32,
    viewport: unsafe extern "C" fn(
        *mut c_void,
        &raster::Viewport,
        Option<&raster::DepthStencil>,
        Option<&raster::StencilFaces>,
    ),
    counter: unsafe extern "C" fn(*mut c_void) -> super::counters::Storage,
    raster: unsafe extern "C" fn(*mut c_void, raster::Raster, *mut Bo),
    slots: unsafe extern "C" fn(*mut c_void, &VertexSlots),
    fixed: unsafe extern "C" fn(*mut c_void, u32, FixedLayout),
    split: unsafe extern "C" fn(*mut c_void, bool, &mut bool) -> *mut c_void,
    completion: &'static finish::Ops,
    variants: &'static variants::Ops,
    selection: unsafe extern "C" fn(*mut c_void) -> variants::Draw,
    log: unsafe extern "C" fn(*const c_char, ...),
    bind_texture: unsafe extern "C" fn(*mut c_void, u32, &Binding, *const c_void),
    used: unsafe extern "C" fn(*mut c_void, u32) -> *mut *mut Bo,
    release_tables: unsafe extern "C" fn(*mut c_void),
}

const _: () = {
    assert!(size_of::<Ops>() == 176 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, batch) == 0 && offset_of!(Ops, perform) == 8);
    assert!(offset_of!(Ops, limits) == 16 && offset_of!(Ops, inputs) == 24);
    assert!(offset_of!(Ops, tables) == 32 && offset_of!(Ops, arena) == 40);
    assert!(offset_of!(Ops, attach) == 48 && offset_of!(Ops, bindings) == 56);
    assert!(offset_of!(Ops, targets) == 64 && offset_of!(Ops, viewport) == 72);
    assert!(offset_of!(Ops, counter) == 80 && offset_of!(Ops, raster) == 88);
    assert!(offset_of!(Ops, slots) == 96);
    assert!(offset_of!(Ops, fixed) == 104 && offset_of!(Ops, split) == 112);
    assert!(offset_of!(Ops, completion) == 120 && offset_of!(Ops, variants) == 128);
    assert!(offset_of!(Ops, selection) == 136 && offset_of!(Ops, log) == 144);
    assert!(offset_of!(Ops, bind_texture) == 152 && offset_of!(Ops, used) == 160);
    assert!(offset_of!(Ops, release_tables) == 168);
};

// Constructed only by pectin_render_encode. No descriptor borrow crosses a
// variant acquisition, subdraw boundary or call to finish.
struct Native<'a> {
    context: *mut c_void,
    recording: Recording,
    ops: &'a Ops,
    copies: Job<'a>,
}

impl Native<'_> {
    fn buffers(&self) -> (u32, u32) {
        // SAFETY: Both preflights run under the lock after vertex binding,
        // with the pipeline and active buffers retained by this pass.
        unsafe { v3d::draw_buffer_counts(self.recording.job, self.recording.draw) }
    }

    fn perform(&self, step: Step, arg: u32) -> u32 {
        // SAFETY: Native steps run serially with no outstanding borrows.
        unsafe { (self.ops.perform)(self.context, step, arg) }
    }

    fn budget(&self) -> Budget {
        // SAFETY: Sample the locked pass and the selected draw variant.
        let limits = unsafe { (self.ops.limits)(self.context) };
        let mut budget = Budget {
            draws: limits.draws,
            units: limits.count,
            ..Budget::default()
        };
        if budget.draws == 0 {
            return budget;
        }
        let mut copies = [MaybeUninit::uninit(); 32];
        // SAFETY: No pass split can invalidate the retained prefix here.
        budget.shadows = unsafe { self.copies.views(&mut copies) };
        budget.transient_depth = limits.has_depth && limits.depth.is_null();
        budget.transient_stencil = limits.has_stencil && limits.stencil.is_null();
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
                    let slot = (*limits.units.add(i)).texture as usize;
                    let texture = &(*limits.state).fs.textures[slot];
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
                (self.ops.log)(
                    c"mfrp:   unit %u: tex %u fmt %u %ux%u pitch %u off %u handle %u, smp %d min %d mag %d addr %d/%d norm %d".as_ptr(),
                    index, u32::from(unit.texture), texture.pixel_format, texture.width,
                    texture.height, texture.pitch, texture.offset, texture.handle,
                    sampler, min, mag, s, t, normalized,
                );
            }
        }
        let effective = binding.effective(texture);
        // SAFETY: This pass still holds the compiler lock. It retains the
        // surface until completion and the callback copies only sampler
        // state. Publish a null surface on failure as in the native path.
        unsafe {
            let surface = self.copies.render(&effective, format);
            (self.ops.bind_texture)(self.context, index, &binding, surface);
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
        // SAFETY: The locked pass supplies disjoint fields and retains each
        // mapped BO in the initialized arena prefix through GPU completion.
        let (arena, cache) = unsafe { ((self.ops.arena)(self.context), self.copies.cache()) };
        // SAFETY: The last retained buffer, when present, owns this prefix.
        let (count, used, current) = unsafe {
            let count = *arena.count;
            let current = count.checked_sub(1).map(|i| (*arena.buffers)[i as usize]);
            (count, *arena.used, current)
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
                (*arena.buffers)[count as usize] = bo;
                *arena.count = count + 1;
            }
            bo
        };
        // SAFETY: The plan fits in the exclusively writable mapping. Publish
        // only this upload prefix, preserving mf_bo_wrote's nonzero marker.
        unsafe {
            *arena.upload = bo;
            *arena.offset = plan.offset;
            *arena.used = plan.end;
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

        // SAFETY: Native code owns both allocations and frees each at Finish.
        let tables = unsafe { (self.ops.tables)(self.context) };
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
            (self.ops.attach)(self.context);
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
            (&stage.buffers, &stage.textures, !(*p.zero).is_null())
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
        // SAFETY: Parameter setup allocated both tables. The locked pass
        // keeps their addresses stable through uploads for this stage.
        let tables = unsafe { (self.ops.bindings)(self.context) };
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
                        let target = &mut (*tables.buffers)[index];
                        let offset = &mut (*tables.offsets)[index];
                        match binding.source {
                            bindings::Source::Upload => {
                                *target = *tables.upload;
                                *offset = *tables.upload_offset;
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
                                    *tables.zero = *tables.upload;
                                    *tables.zero_offset = *tables.upload_offset;
                                    dst.cast::<u8>()
                                        .write_bytes(0, bytes.expect("zero allocation") as usize);
                                }
                                *target = *tables.zero;
                                *offset = *tables.zero_offset;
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
        // SAFETY: The native draw retains the allocation until Finish even
        // if only a prefix can be filled. The descriptor list is disjoint.
        let slots = unsafe { (self.ops.used)(self.context, count) };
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
        self.perform(Step::BindUsed, count) != 0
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
        // SAFETY: Publish the index and raster state in order before the
        // first attribute binding, including on a later upload failure.
        unsafe { (self.ops.raster)(self.context, p.raster(), index) };
        // SAFETY: The active draw owns one primary and four extra slots.
        let tables = unsafe { (self.ops.bindings)(self.context) };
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
                        (*tables.upload, *tables.upload_offset)
                    };
                    let binding = v3d::VertexBuffer { bo, offset, stride };
                    if slot == 0 {
                        tables.vertex.write(binding);
                        tables.last_stride.write(stride);
                    } else {
                        (*tables.extra)[slot as usize - 1] = binding;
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
            (self.ops.slots)(self.context, &slots);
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
/// mfcs_render.h requires synchronous, non-unwinding callbacks and a live
/// context across waits and splits. Between lock and finish keep all views
/// valid and immutable, including selected stage and vertex descriptors and
/// the parameter inputs required by write_render_params. Exclusive, aligned
/// mappings must cover each successful plan and remain live through encoding.
/// Lend a distinct shadow request for the pass. Its operations must satisfy
/// mfcs_shadow.h and release all borrowed input pointers before returning.
/// Keep the source draw readable and the recording addresses stationary.
/// Under the lock, exclusively lend the job with CPU-owned command mappings,
/// a disjoint draw and the initialized tables. Retain the NUL-terminated
/// pipeline name and writable error buffer even before locking. Keep bound
/// resources through GPU completion, including after a job split. Lend
/// exclusive compilation scratch and an uninitialized stencil copy separate
/// from the client state. A null job or pipeline needs only the error span.
// SAFETY: Sole implementation of pectin_render_encode in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_encode(
    recording: Recording,
    context: *mut c_void,
    ops: &Ops,
    request: *mut c_void,
    shadow_ops: &crate::shadow_ffi::acquisition::Ops,
) -> bool {
    if recording.job.is_null() || recording.pipeline.is_null() {
        // SAFETY: Even an incomplete draw supplies a writable error span.
        unsafe {
            super::report(
                recording.error.cast(),
                recording.size,
                format_args!("draw without a pass or pipeline"),
            )
        };
        return false;
    }
    // SAFETY: The pipeline and compiler scratch stay live until translation
    // and any prediction are complete. No stage fields are read before then.
    if !unsafe {
        variants::ensure(
            ops.variants,
            recording.pipeline,
            recording.error,
            recording.size,
            recording.scratch,
        )
    } {
        return false;
    }
    // SAFETY: The translated pipeline publishes both shader records.
    // Only a shader with stencil output needs the client's stencil state.
    let mut batch = unsafe { (ops.batch)(context) };
    // SAFETY: The native state slot and stencil storage are private to this draw.
    unsafe { recording.prepare_stencil(&mut batch) };
    let native = Native {
        context,
        recording,
        ops,
        copies: Job {
            context: request,
            ops: shadow_ops,
        },
    };
    let mut frame = None;
    let mut tables = false;
    let mut selection = None;
    batch.run(
        // SAFETY: Called only for active stencil output, before a subdraw.
        |step| unsafe { native.recording.apply_stencil(step) },
        |step, arg| {
            match step {
                Step::NonEmpty => {
                    let draw = native.recording.source;
                    // SAFETY: Read only the source counts, in draw order.
                    return unsafe { (*draw).vertex_count != 0 && (*draw).instance_count != 0 }
                        .into();
                }
                Step::Prepare => {
                    // SAFETY: A nonempty subdraw owns this projection through
                    // variant selection, with no global lock held yet.
                    let draw = unsafe { (ops.selection)(context) };
                    // SAFETY: Both stage views stay live until selection ends.
                    let ok = unsafe { draw.prepare(ops.variants) };
                    selection = Some(draw);
                    return ok.into();
                }
                Step::ValuesVariant | Step::GeneralVariant => {
                    let specialized = matches!(step, Step::ValuesVariant);
                    return selection
                        .as_ref()
                        .is_some_and(|draw| {
                            // SAFETY: Only a successful Prepare reaches selection.
                            unsafe { draw.select(ops.variants, specialized) }
                        })
                        .into();
                }
                Step::Lock => selection = None,
                Step::SplitResources | Step::SplitList => {
                    let mut prepare = false;
                    // SAFETY: The draw owns a fresh completion context.
                    // No job or target borrows survive across the split.
                    let job = unsafe {
                        let job = (ops.split)(
                            context,
                            matches!(step, Step::SplitResources),
                            &mut prepare,
                        );
                        finish::Native::new(job, ops.completion)
                    };
                    return job.split(prepare).into();
                }
                Step::Params => {
                    // Both allocation slots are initialized even on failure.
                    tables = true;
                    frame = Frame::begin(&native);
                    return frame.is_some().into();
                }
                Step::Finish => {
                    frame = None;
                    // SAFETY: A missing variant skipped Params entirely.
                    // Otherwise release even partially allocated tables
                    // before recording failure and unlocking below.
                    unsafe {
                        if core::mem::take(&mut tables) {
                            (ops.release_tables)(context);
                        }
                        if arg == 0 {
                            *native.recording.failed = true;
                            (ops.log)(c"mfrp: draw failed: %s".as_ptr(), native.recording.error);
                        }
                    }
                }
                _ => {}
            }
            if let Some(active) = &mut frame {
                active.step(&native, step, arg)
            } else {
                native.perform(step, arg)
            }
        },
        || native.budget(),
        |error| {
            native.report(error);
        },
    )
}
