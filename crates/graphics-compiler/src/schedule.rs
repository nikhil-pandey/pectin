//! Ownership decisions for deferred translations and compiled draw variants.
//! Native callbacks retain the pipeline and synchronize each state transition.
#![forbid(unsafe_code)]

pub(crate) mod compile;
#[cfg(test)]
pub(crate) mod parity;

#[repr(u8)]
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Request {
    Poll,
    Draw,
    Predict,
    Worker,
    Cancel,
    Enqueue,
}

#[repr(u8)]
#[cfg_attr(test, derive(Clone, Copy, Debug, PartialEq))]
pub(crate) enum Action {
    Ready,
    Failed,
    Wait,
    Run,
    Queue,
    Ignore,
    Reset,
    Release,
    Forget,
    Create,
}

#[repr(u8)]
#[cfg_attr(test, derive(Clone, Copy, Debug, PartialEq))]
pub(crate) enum Translation {
    Done,
    Pending,
    Queued,
    Running,
    Failed,
}

#[repr(u8)]
#[cfg_attr(test, derive(Clone, Copy, Debug, PartialEq))]
pub(crate) enum Variant {
    Queued,
    Compiling,
    Done,
    Missing,
}

impl Translation {
    pub(crate) fn action(self, request: Request, destroyed: bool) -> Action {
        use Request::*;
        use Translation::*;
        match (request, self) {
            (Poll | Draw, Done) => Action::Ready,
            (Poll | Draw, Failed) => Action::Failed,
            (Poll, Pending) => Action::Queue,
            (Draw, Pending | Queued) => Action::Run,
            (Poll | Draw, _) => Action::Wait,
            (Enqueue, Pending) if !destroyed => Action::Queue,
            (Worker, Queued) if !destroyed => Action::Run,
            (Worker | Cancel, Queued) => Action::Reset,
            _ => Action::Ignore,
        }
    }
}

impl Variant {
    pub(crate) fn action(self, request: Request, ok: bool, destroyed: bool) -> Action {
        use Request::*;
        use Variant::*;
        match (request, self) {
            (Poll, Missing) => Action::Queue,
            (Poll, Done) if ok => Action::Ready,
            (Poll, Done) => Action::Failed,
            (Poll, _) => Action::Wait,
            (Draw | Predict, Missing) => Action::Create,
            (Draw | Predict, Queued) => Action::Run,
            (Draw, Compiling) => Action::Wait,
            (Draw, Done) => Action::Ready,
            (Worker, Queued) if destroyed => Action::Release,
            (Worker, Queued) => Action::Run,
            (Cancel, Queued) => Action::Forget,
            _ => Action::Ignore,
        }
    }
}

// Draws can take over queued work. A wakeup may belong to another variant,
// so recheck the translation under the same lock after every wait or run.
pub(crate) fn ensure_translated(
    mut state: Translation,
    mut advance: impl FnMut(Action) -> Translation,
) -> bool {
    loop {
        match state.action(Request::Draw, false) {
            Action::Ready => return true,
            action @ (Action::Wait | Action::Run) => state = advance(action),
            _ => return false,
        }
    }
}

#[repr(u8)]
#[cfg_attr(test, derive(Clone, Copy, Debug, PartialEq))]
pub(crate) enum TranslationStep {
    Translate = 0,
    Discard = 1,
    FindFields = 2,
    PublishFailure = 3,
    PublishSuccess = 4,
    Predict = 5,
    CompilePrediction = 6,
}

pub(crate) fn run_translation(configured: bool, mut perform: impl FnMut(TranslationStep) -> bool) {
    use TranslationStep::*;
    if !perform(Translate) {
        perform(Discard);
        perform(PublishFailure);
        return;
    }
    // A fragment configuration is supplied only at draw time.
    if !configured {
        perform(FindFields);
    }
    // Publish before prediction. Another thread can claim the same key in
    // between, so prediction uses the same locked lookup as a draw.
    perform(PublishSuccess);
    if !configured && perform(Predict) {
        perform(CompilePrediction);
    }
}

#[repr(u8)]
#[cfg_attr(test, derive(Clone, Copy, Debug, PartialEq))]
pub(crate) enum VariantStep {
    Create = 0,
    TakeOver = 1,
    Release = 2,
    BeginWait = 3,
    Wait = 4,
    EndWait = 5,
    Unlock = 6,
    Compile = 7,
    Relock = 8,
    CheckResult = 9,
    OutOfMemory = 10,
}

// Called with the pipeline locked. Only draws wait or inspect the result.
// A worker or predictor finishes as soon as it has published its own work.
pub(crate) fn schedule_variant(
    state: Variant,
    request: Request,
    destroyed: bool,
    mut perform: impl FnMut(VariantStep) -> bool,
) -> bool {
    use VariantStep::*;
    let draw = request == Request::Draw;
    let action = state.action(request, false, destroyed);
    match action {
        Action::Create => {
            if !perform(Create) {
                perform(Unlock);
                if draw {
                    perform(OutOfMemory);
                }
                return false;
            }
        }
        Action::Run => {
            perform(TakeOver);
        }
        Action::Wait => {
            perform(BeginWait);
            while !perform(Wait) {}
            perform(EndWait);
        }
        Action::Release => {
            perform(Release);
        }
        _ => {}
    }
    if matches!(action, Action::Create | Action::Run) {
        perform(Unlock);
        perform(Compile);
        if !draw {
            return false;
        }
        perform(Relock);
    }
    let ok = draw && perform(CheckResult);
    perform(Unlock);
    ok
}

#[repr(u8)]
#[cfg_attr(test, derive(Clone, Copy, Debug, PartialEq))]
pub(crate) enum PollStep {
    QueueTranslation = 0,
    StillMissing = 1,
    QueueVariant = 2,
    NoWorkers = 3,
}

// Polling never waits. Only a deferred translation or a previously missing
// variant can fall through to a synchronous draw when no worker is available.
pub(crate) fn draw_ready(
    translation: Translation,
    lookup: impl FnOnce() -> Action,
    mut perform: impl FnMut(PollStep) -> bool,
) -> i32 {
    use PollStep::*;
    match translation.action(Request::Poll, false) {
        Action::Failed => return -1,
        Action::Queue => {
            perform(QueueTranslation);
        }
        Action::Ready => match lookup() {
            Action::Failed => return -1,
            Action::Ready => return 1,
            Action::Queue => {
                // A second lookup may find another caller's request.
                if perform(StillMissing) {
                    perform(QueueVariant);
                }
            }
            _ => return 0,
        },
        _ => {}
    }
    i32::from(perform(NoWorkers))
}

#[repr(u8)]
pub(crate) enum QueueStep {
    CreateVariant = 0,
    MarkTranslation = 1,
    Retain = 2,
    Unlock = 3,
    Publish = 4,
    Discard = 5,
}

// A variant request already passed the caller's lookup. Only a translation
// rechecks eligibility under the pipeline lock. Retain before publishing,
// without nesting the pipeline and queue locks.
pub(crate) fn queue_job(
    variant: bool,
    translation: Translation,
    destroyed: bool,
    mut perform: impl FnMut(QueueStep) -> bool,
) {
    use QueueStep::*;
    let accepted = if variant {
        perform(CreateVariant)
    } else {
        matches!(
            translation.action(Request::Enqueue, destroyed),
            Action::Queue
        )
    };
    if accepted {
        if !variant {
            perform(MarkTranslation);
        }
        perform(Retain);
    }
    perform(Unlock);
    perform(if accepted { Publish } else { Discard });
}

// Check the count while still holding the queue lock, including a successful
// start in the result used for the first-draw diagnostic.
pub(crate) fn assign_worker(
    threads: &mut u32,
    idle: u32,
    limit: impl FnOnce() -> u32,
    start: impl FnOnce() -> bool,
) -> bool {
    if idle == 0 && *threads < limit() && start() {
        *threads += 1;
    }
    *threads == 0
}

// Draws may have taken over work since the list was detached. Inspect each
// job under its pipeline lock and drop even a taken-over job's reference.
pub(crate) fn cancel_background<Job>(
    mut head: Option<Job>,
    mut lock: impl FnMut(&Job) -> (Variant, Translation),
    mut finish: impl FnMut(Job, Action) -> Option<Job>,
) -> u32 {
    let mut cancelled = 0u32;
    while let Some(job) = head {
        let (variant, translation) = lock(&job);
        let action = match variant {
            Variant::Missing => translation.action(Request::Cancel, false),
            _ => variant.action(Request::Cancel, false, false),
        };
        if matches!(action, Action::Forget | Action::Reset) {
            cancelled = cancelled.wrapping_add(1);
        }
        head = finish(job, action);
    }
    cancelled
}

#[cfg(native_mfcs_test)]
pub(crate) fn pipeline_status(state: Translation, mut next: impl FnMut() -> Variant) -> (i32, u32) {
    let mut completed = 0u32;
    loop {
        match next() {
            Variant::Missing => break,
            Variant::Done => completed = completed.wrapping_add(1),
            Variant::Queued | Variant::Compiling => {}
        }
    }
    let translated = match state {
        Translation::Done => 1,
        Translation::Failed => -1,
        _ => 0,
    };
    (translated, completed)
}

pub(crate) fn thread_limit(setting: i32, configured: u32, active: impl FnOnce() -> i32) -> u32 {
    if (1..=16).contains(&setting) {
        return setting as u32;
    }
    if configured != 0 {
        return configured.min(16);
    }
    match active() {
        ..=0 => 2,
        n => n.min(4) as u32,
    }
}

const _: () = {
    use Request::*;
    assert!(Action::Ready as u8 == 0 && Action::Failed as u8 == 1 && Action::Wait as u8 == 2);
    assert!(Action::Run as u8 == 3 && Action::Queue as u8 == 4 && Action::Ignore as u8 == 5);
    assert!(Action::Reset as u8 == 6 && Action::Release as u8 == 7);
    assert!(Action::Forget as u8 == 8 && Action::Create as u8 == 9);
    assert!(Poll as u8 == 0 && Draw as u8 == 1 && Predict as u8 == 2);
    assert!(Worker as u8 == 3 && Cancel as u8 == 4 && Enqueue as u8 == 5);
    assert!(Translation::Done as u8 == 0 && Translation::Pending as u8 == 1);
    assert!(
        Translation::Queued as u8 == 2
            && Translation::Running as u8 == 3
            && Translation::Failed as u8 == 4
    );
    assert!(Variant::Queued as u8 == 0 && Variant::Compiling as u8 == 1);
    assert!(Variant::Done as u8 == 2 && Variant::Missing as u8 == 3);
};

#[repr(u8)]
#[cfg_attr(test, derive(Clone, Copy, Debug, PartialEq))]
pub(crate) enum VertexStep {
    InputsMatch = 0,
    DropVertex = 1,
    ReportMismatch = 2,
    DropCoordinate = 3,
    FreeSource = 4,
    DropPipeline = 5,
    FindLender = 6,
    StartTimer = 7,
    Borrow = 8,
    Finish = 9,
    Compile = 10,
}

#[repr(u8)]
#[cfg_attr(test, derive(Clone, Copy, Debug, PartialEq))]
pub(crate) enum VertexResult {
    Failed = 0,
    Borrowed = 1,
    Parallel = 2,
    Serial = 3,
}

// All compiler helpers have joined. A speculative vertex shader can only
// be used with the exact fragment inputs it was compiled against. Even a
// usable shader yields to an existing variant with compatible inputs.
pub(crate) fn finish_vertex(
    started: bool,
    vertex: bool,
    fragment: bool,
    coordinate: bool,
    mut step: impl FnMut(VertexStep) -> bool,
) -> VertexResult {
    use VertexStep::*;
    let predicted = started && vertex && fragment;
    let parallel = predicted && step(InputsMatch);
    if started && !parallel {
        step(DropVertex);
        if predicted {
            step(ReportMismatch);
        }
    }
    if !fragment || !coordinate {
        if parallel {
            step(DropVertex);
        }
        step(DropCoordinate);
        step(FreeSource);
        if fragment {
            step(DropPipeline);
        }
        return VertexResult::Failed;
    }

    let lender = step(FindLender);
    step(StartTimer);
    let (operation, result) = if lender {
        if parallel {
            step(DropVertex);
        }
        step(DropCoordinate);
        step(FreeSource);
        (Borrow, VertexResult::Borrowed)
    } else if parallel {
        step(FreeSource);
        (Finish, VertexResult::Parallel)
    } else {
        (Compile, VertexResult::Serial)
    };
    if step(operation) {
        result
    } else {
        VertexResult::Failed
    }
}

// A creator releases its claim on the shared description under the registry
// lock, then drops its pipeline reference outside that lock. A queued job
// holds only the latter, even if a draw has already taken over its work.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct References {
    pub(crate) total: u32,
    creators: u32,
    pub(crate) destroyed: bool,
}

#[repr(u8)]
pub(crate) enum ReferenceEvent {
    Create = 0,
    Share = 1,
    Queue = 2,
    Close = 3,
    Release = 4,
}

impl References {
    pub(crate) fn update(mut self, event: ReferenceEvent) -> Self {
        use ReferenceEvent::*;
        match event {
            Create => {
                self.total = 1;
                self.creators = 1;
                self.destroyed = false;
            }
            Share => {
                self.creators = self.creators.wrapping_add(1);
                self.total = self.total.wrapping_add(1);
            }
            Queue => self.total = self.total.wrapping_add(1),
            Close => {
                self.creators = self.creators.wrapping_sub(1);
                if self.creators == 0 {
                    self.destroyed = true;
                }
            }
            Release => self.total = self.total.wrapping_sub(1),
        }
        self
    }
}

const _: () = {
    use ReferenceEvent::*;
    use core::mem::offset_of;
    assert!(Create as u8 == 0 && Share as u8 == 1 && Queue as u8 == 2);
    assert!(Close as u8 == 3 && Release as u8 == 4);
    assert!(size_of::<References>() == 12 && align_of::<References>() == 4);
    assert!(offset_of!(References, total) == 0 && offset_of!(References, creators) == 4);
    assert!(offset_of!(References, destroyed) == 8);
};
