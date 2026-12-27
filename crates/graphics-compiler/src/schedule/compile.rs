//! Render variant compilation. Only the native callbacks touch Mesa shaders,
//! worker storage, clocks or the pipeline's lock.
use super::{Variant, VertexResult, VertexStep, finish_vertex};
use crate::texture::{INLINE, Key, SLOTS};
use core::mem::offset_of;

#[repr(C)]
#[derive(PartialEq)]
pub(crate) struct Bindings {
    formats: [u8; SLOTS],
    swizzles: [u32; SLOTS],
    samplers: [Key; SLOTS + INLINE],
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Candidate {
    state: u8,
    layer: u8,
    points: u8,
    current: bool,
    ok: bool,
}

#[repr(u8)]
pub(crate) enum Probe {
    Compatible = 0,
    HasProgram = 1,
    Borrowed = 2,
    InputsMatch = 3,
}

// The list is newest first. Until a variant publishes Done, its shader
// records may still be changing on another thread.
pub(crate) fn lender<'a>(
    bindings: &Bindings,
    layer: u8,
    points: u8,
    compiled_fragment: bool,
    mut candidates: impl Iterator<Item = (Candidate, &'a Bindings)>,
    mut probe: impl FnMut(Probe) -> bool,
) -> bool {
    use Probe::*;
    layer == 0
        && candidates.any(|(other, key)| {
            !other.current
                && other.state == Variant::Done as u8
                && other.ok
                && other.layer == 0
                && other.points == points
                && key == bindings
                && if compiled_fragment {
                    probe(Compatible)
                } else {
                    probe(HasProgram) && !probe(Borrowed) && probe(InputsMatch)
                }
        })
}

#[repr(u8)]
pub(crate) enum Prediction {
    FindLender = 0,
    Start = 1,
    FreeClone = 2,
}

pub(crate) fn start_vertex(
    enabled: bool,
    valid: bool,
    mut step: impl FnMut(Prediction) -> bool,
) -> bool {
    use Prediction::*;
    if !enabled || !valid || step(FindLender) {
        return false;
    }
    if !step(Start) {
        step(FreeClone);
        return false;
    }
    true
}

#[repr(C)]
pub(crate) struct Options {
    layer: u8,
    points: u8,
    xr: bool,
    writes_color: bool,
    stencil: bool,
}

#[repr(u8)]
pub(crate) enum Step {
    CloneFragment = 0,
    PackXr = 1,
    XrPacked = 2,
    CleanXr = 3,
    LowerFragment = 4,
    ValidateFragment = 5,
    LowerStencil = 6,
    FlipPoints = 7,
    CloneVertex = 8,
    LowerPointSize = 9,
    LowerVertex = 10,
    PrepareVertex = 11,
    FreeFragment = 12,
    FreeVertex = 13,
    CompileLayerFragment = 14,
    CompileLayerVertex = 15,
    StartCoordinate = 16,
    CompileFragment = 17,
    JoinCoordinate = 18,
    RunCoordinate = 19,
    VertexStarted = 20,
    JoinVertex = 21,
    StopTimer = 22,
}

#[repr(u8)]
pub(crate) enum Outcome {
    InvalidXr = 0,
    LowerFailed = 1,
    CompileFailed = 2,
    LayerFailed = 3,
    Layered = 4,
    Borrowed = 5,
    Parallel = 6,
    Serial = 7,
}

pub(crate) fn run(
    options: Options,
    mut perform: impl FnMut(Step, u8) -> bool,
    vertex: impl FnMut(VertexStep) -> bool,
) -> Outcome {
    use Step::*;
    let mut step = |action| perform(action, 0);
    step(CloneFragment);
    if options.xr {
        if !step(PackXr) || (options.writes_color && !step(XrPacked)) {
            step(FreeFragment);
            return Outcome::InvalidXr;
        }
        step(CleanXr);
    }
    if !step(LowerFragment) {
        step(FreeFragment);
        return Outcome::LowerFailed;
    }
    step(ValidateFragment);
    if options.stencil {
        step(LowerStencil);
    }
    if options.points == 2 {
        step(FlipPoints);
    }

    step(CloneVertex);
    if options.points != 0 {
        step(LowerPointSize);
    }
    if !step(LowerVertex) {
        step(FreeVertex);
        step(FreeFragment);
        return Outcome::LowerFailed;
    }
    step(PrepareVertex);

    // Layered draws need the actual fragment inputs to build their
    // geometry shader. Each compile takes its source even on failure.
    if options.layer != 0 {
        if !step(CompileLayerFragment) {
            step(FreeVertex);
            return Outcome::CompileFailed;
        }
        return if perform(CompileLayerVertex, options.layer - 1) {
            Outcome::Layered
        } else {
            Outcome::LayerFailed
        };
    }

    let threaded = step(StartCoordinate);
    let fragment = step(CompileFragment);
    // Even a failed fragment compile can have started a vertex worker.
    // Drain both workers before inspecting results or releasing resources.
    let coordinate = step(if threaded {
        JoinCoordinate
    } else {
        RunCoordinate
    });
    let started = step(VertexStarted);
    let ready = started && step(JoinVertex);
    let result = finish_vertex(started, ready, fragment, coordinate, vertex);
    if fragment && coordinate {
        step(StopTimer);
    }
    match result {
        VertexResult::Failed => Outcome::CompileFailed,
        VertexResult::Borrowed => Outcome::Borrowed,
        VertexResult::Parallel => Outcome::Parallel,
        VertexResult::Serial => Outcome::Serial,
    }
}

const _: () = {
    assert!(size_of::<Bindings>() == 464 && align_of::<Bindings>() == 4);
    assert!(offset_of!(Bindings, formats) == 0 && offset_of!(Bindings, swizzles) == 16);
    assert!(offset_of!(Bindings, samplers) == 80);
    assert!(size_of::<Candidate>() == 5 && align_of::<Candidate>() == 1);
    assert!(offset_of!(Candidate, state) == 0 && offset_of!(Candidate, layer) == 1);
    assert!(offset_of!(Candidate, points) == 2 && offset_of!(Candidate, current) == 3);
    assert!(offset_of!(Candidate, ok) == 4);
    assert!(size_of::<Options>() == 5 && align_of::<Options>() == 1);
    assert!(offset_of!(Options, layer) == 0 && offset_of!(Options, points) == 1);
    assert!(offset_of!(Options, xr) == 2 && offset_of!(Options, writes_color) == 3);
    assert!(offset_of!(Options, stencil) == 4);
};
