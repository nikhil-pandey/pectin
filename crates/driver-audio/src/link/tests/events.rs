// SPDX-License-Identifier: MIT
//! Cancellation rows from tests/drivers/hdmi_audio_slot_test.cpp at 2f070245.
use super::{Bank, Case, Event, Trial, each_configuration};

impl Case {
    fn inject(&mut self, event: Event, occurrence: u32, reconnect: bool, busy: u32) {
        *self.trial() = Trial {
            event,
            occurrence,
            reconnect,
            busy,
            ..Trial::default()
        };
    }

    fn change(
        &mut self,
        restoring: bool,
        event: Event,
        occurrence: u32,
        reconnect: bool,
        busy: u32,
    ) {
        self.reset();
        if restoring {
            assert!(self.start());
        }
        let pinned = self.buffer.as_ptr();
        self.inject(event, occurrence, reconnect, busy);
        if restoring {
            assert!(self.stop());
        } else {
            assert!(!self.start());
        }
        let trial = self.trial();
        assert!(trial.changed && trial.stale == 0 && trial.starts == 0);
        assert!(!self.session.owned && !self.session.dma_stuck);
        assert!(!self.buffer.is_empty() && self.buffer.as_ptr() == pinned);
        assert_eq!(*self.word(Bank::Dma, 4), 0);
    }
}

fn cancel_each_access(case: &mut Case, reconnect: bool) {
    // Measure each event on a valid stream. Inject at every occurrence
    // including the final packet confirmation and the last gate read.
    for restoring in [false, true] {
        for event in [
            Event::Packet,
            Event::Status,
            Event::Config,
            Event::SavedWord,
            Event::Clock,
            Event::Gate,
        ] {
            case.reset();
            if restoring {
                assert!(case.start());
            }
            case.inject(event, u32::MAX, false, 0);
            assert!(if restoring { case.stop() } else { case.start() });
            let count = case.trial().hits;
            assert!(count > 0);
            if !restoring {
                case.clear();
                assert!(case.stop());
            }
            for index in 1..=count {
                case.change(restoring, event, index, reconnect, 0);
            }
        }
    }

    if case.armed {
        case.reset();
        case.inject(Event::Config, u32::MAX, false, 101);
        assert!(!case.start() && case.trial().arms == 1);
        let count = case.trial().hits;
        for index in 1..=count {
            case.change(false, Event::Config, index, reconnect, 101);
        }
    }
}

fn cancel_start_or_stop(case: &mut Case, reconnect: bool) {
    // Two presence words followed by eight transmitter words.
    for word in 1..=10 {
        case.change(false, Event::Fault, word, reconnect, 0);
        let trial = case.trial();
        assert!(trial.hits == word && trial.words == 0 && trial.resets == 0);
    }
    cancel_each_access(case, reconnect);
    case.change(true, Event::Delay, 1, reconnect, 1);
    for step in 1..=11 {
        case.change(false, Event::Setup, step, reconnect, 0);
        let trial = case.trial();
        assert!(trial.words == 0 && trial.resets == 0 && trial.hits == step);
    }
    for missed in [1, 50, 100] {
        case.change(false, Event::Delay, missed, reconnect, 101);
        let trial = case.trial();
        assert!(trial.polls == missed && trial.sleeps == missed);
    }
}

#[test]
fn notifications() {
    each_configuration(|case| {
        for reconnect in [false, true] {
            cancel_start_or_stop(case, reconnect);
        }
        // A notification during any delayed read cancels the retry.
        for word in 1..=9 {
            case.reset();
            assert!(case.start());
            case.clear();
            case.trial().busy = 100;
            assert!(!case.stop());
            case.inject(Event::SavedWord, word, true, 0);
            assert!(case.stop());
            let trial = case.trial();
            assert!(trial.changed && trial.stale == 0 && trial.words == 0);
            assert!(!case.pending());
        }
    });
}
