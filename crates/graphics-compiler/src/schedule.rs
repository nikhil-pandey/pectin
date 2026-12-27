//! Ownership decisions for deferred translations and compiled draw variants.
//! The native caller samples state and applies the action under the pipeline lock.
#![forbid(unsafe_code)]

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
pub(crate) enum Translation {
    Done,
    Pending,
    Queued,
    Running,
    Failed,
}

#[repr(u8)]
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

pub(crate) fn thread_limit(setting: i32, configured: u32, active: impl FnOnce() -> i32) -> u32 {
    if (1..=16).contains(&setting) {
        return setting as u32;
    }
    if configured != 0 {
        return configured;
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
