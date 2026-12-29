//! Render variant compilation. Only the native callbacks touch Mesa shaders,
//! worker storage, clocks or the pipeline's lock.
use super::{Variant, VertexResult, VertexStep, finish_vertex};
use crate::render::stage::VariantKey;
use core::mem::offset_of;

#[repr(u8)]
pub(crate) enum Probe {
    Compatible = 0,
    HasProgram = 1,
    Borrowed = 2,
    InputsMatch = 3,
}

// The list is newest first. Until a variant publishes Done, its shader
// records may still be changing on another thread.
pub(crate) fn lender<'a, T: Copy + Eq>(
    requested: T,
    key: &VariantKey,
    compiled_fragment: bool,
    mut candidates: impl Iterator<Item = (T, Variant, bool, &'a VariantKey)>,
    mut probe: impl FnMut(T, Probe) -> bool,
) -> Option<T> {
    use Probe::*;
    let (bindings, layer, points) = key.vertex();
    if layer != 0 {
        return None;
    }
    candidates.find_map(|(entry, state, ok, other)| {
        if entry == requested || !matches!(state, Variant::Done) || !ok {
            return None;
        }
        let (other_bindings, other_layer, other_points) = other.vertex();
        if other_layer != 0 || other_points != points || other_bindings != bindings {
            return None;
        }
        let compatible = if compiled_fragment {
            probe(entry, Compatible)
        } else {
            probe(entry, HasProgram) && !probe(entry, Borrowed) && probe(entry, InputsMatch)
        };
        compatible.then_some(entry)
    })
}

#[repr(u8)]
pub(crate) enum Prediction {
    FindLender = 0,
    Start = 1,
    FreeClone = 2,
    Enabled = 3,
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
    assert!(size_of::<Options>() == 5 && align_of::<Options>() == 1);
    assert!(offset_of!(Options, layer) == 0 && offset_of!(Options, points) == 1);
    assert!(offset_of!(Options, xr) == 2 && offset_of!(Options, writes_color) == 3);
    assert!(offset_of!(Options, stencil) == 4);
};
