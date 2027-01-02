//! Paired clip shaders, visibility and depth from tests/graphics/test_clip.c
//! at b86840be. Stages compiled separately would miss generated clip inputs.

use super::{
    Buffer, Descriptor, Fixture, Pass, diagnostic, mfrp_pass_begin, mfrp_pass_end,
    mfrp_pipeline_create, mfrp_pipeline_destroy, pthread_mutex_lock, pthread_mutex_unlock,
    rp_get_variant,
};
use crate::pass_ffi::{FixtureInput, fixture_draw};
use crate::render::stage::VariantKey;
use crate::shadow_ffi::storage::PassOps;
use core::ffi::{CStr, c_char, c_int, c_void};
use core::mem::offset_of;
use core::ptr::{self, NonNull};
use pectin_graphics_v3d::compiler::{Prediction, draw_packets, finish_tile_lists, inputs_equal};

type Ptr = *mut c_void;
type Error = [u8; 256];
type Results = [u64; 4];

#[repr(C)]
struct Vertex {
    name: *const c_char,
    attributes: u32,
    targets: u32,
    types: [u8; 2],
    components: [u8; 2],
    write_mask: u8,
    blend: u8,
    read_only: bool,
}

#[repr(C)]
struct Program {
    pipeline: *const c_void,
    instructions: u32,
    msaa: bool,
    fragment: bool,
    writes_z: bool,
    writes_z_from_fep: bool,
    disable_ez: bool,
}

const _: () = {
    assert!(size_of::<Vertex>() == 24 && offset_of!(Vertex, attributes) == 8);
    assert!(offset_of!(Vertex, types) == 16 && offset_of!(Vertex, read_only) == 22);
    assert!(size_of::<Program>() == 24 && offset_of!(Program, instructions) == 8);
    assert!(offset_of!(Program, msaa) == 12 && offset_of!(Program, disable_ez) == 16);
};

// SAFETY: compiler_abi.c checks the two observations against its own
// records. mfcs.h describes the pass-owned counter storage and results.
unsafe extern "C" {
    fn pectin_fixture_vertex(pipeline: Ptr) -> Vertex;
    fn pectin_fixture_program(variant: Ptr) -> Program;
    fn pectin_fixture_clip_slot(distance: u32, component: u32) -> u8;
    fn pectin_fixture_job(pass: Ptr, counter: &mut *mut Buffer) -> Ptr;
    fn pectin_fixture_storage(lock: &mut Ptr) -> *const PassOps;
    fn mfrp_pass_set_visibility(pass: Ptr, results: *mut u64, size: usize, add: c_int);
    fn mfrp_pass_count_at(
        pass: Ptr,
        offset: u32,
        boolean: c_int,
        error: *mut u8,
        capacity: usize,
    ) -> c_int;
}

struct Pipeline(NonNull<c_void>);

impl Pipeline {
    /// # Safety
    /// The pipeline must borrow a live module and valid entry names.
    unsafe fn create(desc: &Descriptor, error: &mut Error) -> Option<Self> {
        // SAFETY: Synchronous creation finishes before releasing the descriptor.
        NonNull::new(unsafe { mfrp_pipeline_create(desc, error.as_mut_ptr(), error.len()) })
            .map(Self)
    }

    fn matches(
        self,
        key: &VariantKey,
        error: &mut Error,
        check: impl FnOnce(Vertex, Program) -> bool,
    ) -> bool {
        let pipeline = self.0.as_ptr();
        // SAFETY: The pipeline retains the compiled entry and both stages
        // through the check. No deferred translation can mutate the result.
        let matches = unsafe {
            let variant = rp_get_variant(pipeline, key, error.as_mut_ptr(), error.len());
            !variant.is_null()
                && check(
                    pectin_fixture_vertex(pipeline),
                    pectin_fixture_program(variant),
                )
        };
        if matches {
            self.release();
        }
        matches
    }

    fn release(self) {
        // SAFETY: Ownership of the creator's one reference ends here.
        unsafe { mfrp_pipeline_destroy(self.0.as_ptr()) };
    }
}

fn counters(list: &[u8], address: u32) -> usize {
    let [a, b, c, d] = address.to_le_bytes();
    list.windows(5).filter(|p| *p == [92, a, b, c, d]).count()
}

struct CountingPass(NonNull<c_void>);

impl CountingPass {
    /// # Safety
    /// Keep the target and writable result array live until end or release.
    unsafe fn begin(
        desc: &Pass,
        results: &mut Results,
        add: bool,
        error: &mut Error,
    ) -> Option<Self> {
        // SAFETY: The target is initialized, and each result registration
        // borrows four disjoint words until the pass finishes.
        unsafe {
            let pass = NonNull::new(mfrp_pass_begin(desc, error.as_mut_ptr(), error.len()))?;
            mfrp_pass_set_visibility(
                pass.as_ptr(),
                results.as_mut_ptr(),
                size_of::<Results>(),
                add.into(),
            );
            Some(Self(pass))
        }
    }

    fn count(&self, offset: u32, boolean: bool, error: &mut Error) -> bool {
        // SAFETY: The native query validates each offset, including invalid
        // alignment and end-of-buffer inputs, before reserving a counter.
        unsafe {
            mfrp_pass_count_at(
                self.0.as_ptr(),
                offset,
                boolean.into(),
                error.as_mut_ptr(),
                error.len(),
            ) != 0
        }
    }

    fn draw(
        &self,
        pipeline: &Pipeline,
        vertices: &[u8; 60],
        visibility: u32,
        error: &mut Error,
    ) -> bool {
        // SAFETY: The pass uses this pipeline and owns all retained copies
        // of the three twenty-byte vertices after the synchronous call.
        unsafe {
            fixture_draw(
                self.0.as_ptr(),
                pipeline.0.as_ptr(),
                FixtureInput::Vertices(vertices, visibility),
                [0., 0., 64., 64., 0., 1.],
                error,
            )
        }
    }

    fn job(&self) -> (Ptr, *mut Buffer) {
        let mut counter = ptr::null_mut();
        // SAFETY: This pass owns its job and any allocated counter BO.
        let job = unsafe { pectin_fixture_job(self.0.as_ptr(), &mut counter) };
        (job, counter)
    }

    fn counter_packets(&self) -> bool {
        let (job, counter) = self.job();
        // SAFETY: The offline draws have finished recording. This pass owns
        // the counter until end and the GPU has no access to its mapping.
        unsafe {
            let Some(counter) = counter.as_ref() else {
                return false;
            };
            let list = draw_packets(job);
            let ok = counters(&list, counter.offset + 8) == 2 && counters(&list, 0) == 1;
            counter.map.cast::<u32>().add(2).write(1234);
            ok
        }
    }

    /// # Safety
    /// Reserve all four counters on this offline pass before writing.
    unsafe fn write_counts(&self) {
        let (_, counter) = self.job();
        // SAFETY: Four counters were reserved successfully, and the offline
        // mapping remains CPU-owned until end. Simulate two GPU updates.
        unsafe {
            let words = counter
                .as_ref()
                .expect("visibility counter")
                .map
                .cast::<u32>();
            words.add(1).write(300);
            words.write(300);
        }
    }

    fn end(self, error: &mut Error) -> bool {
        // SAFETY: End consumes one pass and releases its result array.
        unsafe {
            mfrp_pass_end(
                self.0.as_ptr(),
                ptr::null_mut(),
                error.as_mut_ptr(),
                error.len(),
            ) != 0
        }
    }

    fn check_tiles(self, counted: bool) -> bool {
        let (job, _) = self.job();
        // SAFETY: Finish this unsubmitted job once while the pass owns all
        // mappings. The return is an independent copy of the tile lists.
        let Some(list) = (unsafe { finish_tile_lists(job) }) else {
            return false;
        };
        // Branch to the implicit list, then disable the counter at address zero.
        let off = [21, 0, 92, 0, 0, 0, 0];
        if list.windows(off.len()).filter(|p| *p == off).count() != usize::from(counted) {
            return false;
        }
        let mut lock = ptr::null_mut();
        // SAFETY: Release the unsubmitted pass under the native compiler
        // lock. No queued work retains it and the storage table is static.
        unsafe {
            let storage = pectin_fixture_storage(&mut lock);
            pthread_mutex_lock(lock);
            (*storage).release(self.0.as_ptr());
            pthread_mutex_unlock(lock);
        }
        true
    }
}

fn visibility(desc: &Pass, pipeline: &Pipeline, error: &mut Error) -> bool {
    let mut results = [9; 4];
    let vertices = [0; 60];
    // SAFETY: The target remains allocated and the results do not move.
    let Some(pass) = (unsafe { CountingPass::begin(desc, &mut results, false, error) }) else {
        eprintln!("counting pass failed: {}", diagnostic(error));
        return false;
    };
    if !(pass.count(0, false, error)
        && pass.count(16, false, error)
        && !pass.count(32, false, error)
        && !pass.count(4, false, error)
        && [0, 17, 17, 0]
            .into_iter()
            .all(|mode| pass.draw(pipeline, &vertices, mode, error))
        && pass.counter_packets()
        && pass.end(error)
        && results == [0, 9, 1234, 9])
    {
        eprintln!("visibility results failed: {}", diagnostic(error));
        return false;
    }

    for (add, want) in [(false, [1, 300, 0, 0]), (true, [3, 600, 0, 4])] {
        if add {
            results[0] = 2;
            results[3] = 4;
        }
        // SAFETY: Each prior pass ended before reusing these four words.
        let Some(pass) = (unsafe { CountingPass::begin(desc, &mut results, add, error) }) else {
            eprintln!("boolean pass failed: {}", diagnostic(error));
            return false;
        };
        let ok = (0..4).all(|i| pass.count(i * 8, i != 1, error));
        if ok {
            // SAFETY: Every count reservation above succeeded.
            unsafe { pass.write_counts() };
        }
        if !ok || !pass.end(error) || results != want {
            eprintln!(
                "boolean or added visibility results failed: {}",
                diagnostic(error)
            );
            return false;
        }
    }

    for counted in [false, true] {
        // SAFETY: Each job is finished and freed without submitting before
        // borrowing the same result array for the next pair of draws.
        let pass = unsafe { CountingPass::begin(desc, &mut results, false, error) };
        if let Some(pass) = &pass {
            for mode in [u32::from(counted), 0] {
                if !pass.draw(pipeline, &vertices, mode, error) {
                    eprintln!("counting draw failed: {}", diagnostic(error));
                    return false;
                }
            }
        }
        if !pass.is_some_and(|pass| pass.check_tiles(counted)) {
            let mode = if counted { "with" } else { "without" };
            eprintln!("tiles of a pass {mode} counting: wrong counter state at their end");
            return false;
        }
    }
    true
}

pub(super) fn run(fixture: &Fixture) -> bool {
    let mut error = [0; 256];
    let mut desc =
        Descriptor::target_fixture(&fixture.bitcode, c"clip_vertex", c"clip_fragment", 81, None);
    desc.state.vertex_fixture(20, [31, 13], 16);
    // SAFETY: The key is an integer record, including explicit reserved
    // bytes. The original variant requests use one unspecialized zero key.
    let key: VariantKey = unsafe { core::mem::zeroed() };
    // SAFETY: Every descriptor below uses this retained module, static
    // stage names and no linked functions or function constants.
    let create = |desc: &Descriptor, error: &mut Error| unsafe { Pipeline::create(desc, error) };
    let slots: [_; 6] = core::array::from_fn(|i| {
        // SAFETY: These are the first six clip-distance components. Mesa
        // packs the varying and component using the real compiler helper.
        unsafe { pectin_fixture_clip_slot(i as u32 / 4, i as u32 % 4) }
    });
    let inputs = Prediction::expected(&slots);
    let clipped = create(&desc, &mut error).is_some_and(|pipeline| {
        pipeline.matches(&key, &mut error, |vertex, program| {
            vertex.attributes == 2
                && vertex.types[1] == 8
                && vertex.components[1] == 2
                // SAFETY: The published fragment is read before destroying the pipeline.
                && unsafe { inputs_equal(program.pipeline, &inputs) }
        })
    });
    if !clipped {
        eprintln!("clip pipeline failed: {}", diagnostic(&error));
        return false;
    }
    println!("PASS integer vertex fetch, bit extraction and six clip distances");

    let (handle, va, _) = fixture.buffer(64 * 64 * 4, c"target");
    let pass = Pass::color_fixture(handle, va, 81, 64, 256, 0);
    let Some(pipeline) = create(&desc, &mut error) else {
        eprintln!("counting pass failed: {}", diagnostic(&error));
        return false;
    };
    if !visibility(&pass, &pipeline, &mut error) {
        return false;
    }
    pipeline.release();
    println!("PASS visibility results: counted draws, 0 without draws, other bytes unchanged");

    desc.select_stages(c"packed_vertex", Some(c"depth_fragment"));
    desc.state.clip_target(252, 1, false);
    desc.state.vertex_fixture(4, [1, 1], 2);
    let depth = create(&desc, &mut error).is_some_and(|pipeline| {
        pipeline.matches(&key, &mut error, |vertex, program| {
            program.fragment
                && program.writes_z
                && !program.writes_z_from_fep
                && program.disable_ez
                && vertex.attributes == 2
                && vertex.types == [10, 9]
                && vertex.components == [2, 2]
        })
    });
    if !depth {
        eprintln!(
            "packed attributes and fragment depth failed: {}",
            diagnostic(&error)
        );
        return false;
    }
    println!("PASS UChar2 numeric and integer fetch, explicit fragment depth and late depth test");

    desc.select_stages(c"clip_vertex", Some(c"facing_fragment"));
    desc.state.clip_target(0, 1, false);
    desc.state.vertex_fixture(20, [31, 13], 16);
    if !create(&desc, &mut error)
        .is_some_and(|pipeline| pipeline.matches(&key, &mut error, |_, _| true))
    {
        eprintln!("facing fragment failed: {}", diagnostic(&error));
        return false;
    }
    println!("PASS a fragment function past the 64th of its stage, and a bool truncated to a bool");

    desc.select_stages(c"packed_vertex", Some(c"samples_fragment"));
    desc.state.vertex_fixture(4, [1, 1], 2);
    let mut size = [0; 2];
    for (i, samples) in [1, 4].into_iter().enumerate() {
        desc.state.clip_target(0, samples, false);
        let valid = create(&desc, &mut error).is_some_and(|pipeline| {
            pipeline.matches(&key, &mut error, |_, program| {
                size[i] = program.instructions;
                program.msaa == (i == 1)
            })
        });
        if !valid {
            eprintln!("sample count {samples} failed: {}", diagnostic(&error));
            return false;
        }
    }
    if size[1] >= size[0] {
        eprintln!(
            "get_num_samples is not a constant: {} and {} instructions",
            size[0], size[1]
        );
        return false;
    }
    println!("PASS get_num_samples is the sample count of the pass");

    desc.select_stages(c"packed_vertex", None);
    desc.state.clip_target(252, 1, true);
    desc.state.vertex_fixture(4, [1, 1], 2);
    let depth_only = create(&desc, &mut error).is_some_and(|pipeline| {
        pipeline.matches(&key, &mut error, |vertex, program| {
            // SAFETY: The compiler owns the terminated name until release.
            let name = unsafe { CStr::from_ptr(vertex.name) };
            program.fragment
                && name == c"packed_vertex+-"
                && vertex.write_mask == 0
                && vertex.blend == 0
                && vertex.targets == 0
                && vertex.read_only
        })
    });
    if !depth_only {
        eprintln!("depth-only pipeline failed: {}", diagnostic(&error));
        return false;
    }
    println!("PASS a render pipeline without a fragment function writes no colour");
    true
}
