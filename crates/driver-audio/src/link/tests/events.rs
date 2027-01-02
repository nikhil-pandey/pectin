// SPDX-License-Identifier: MIT
//! Cancellation rows from tests/drivers/hdmi_audio_slot_test.cpp at 2f070245.
//! DMA notification and reset cases at b836665d.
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

fn cancel_dma(case: &mut Case, reconnect: bool) {
    for event in [
        Event::Descriptor,
        Event::Activate,
        Event::Confirmation,
        Event::Pause,
    ] {
        // The reset can succeed, leave the descriptor installed or return a busy channel.
        for failure in 0..3 {
            case.reset();
            let pinned = case.buffer.as_ptr();
            case.inject(event, 1, reconnect, 0);
            case.trial().fail_dma = event == Event::Pause;
            case.trial().stuck = failure == 1;
            case.trial().after_reset_busy = failure == 2;
            assert!(!case.start());
            let trial = case.trial();
            assert!(trial.changed && trial.stale == 0);
            assert_eq!(trial.starts, u32::from(event != Event::Descriptor));
            assert!(trial.resets == 1 && trial.shutdown_writes == 2);
            let reset_pauses = if trial.stuck { 100 } else { 0 };
            assert_eq!(
                trial.pauses,
                u32::from(event == Event::Pause) + reset_pauses
            );
            assert!(!case.session.owned && case.session.dma_stuck == (failure != 0));
            assert!(!case.buffer.is_empty() && case.buffer.as_ptr() == pinned);
            assert_eq!(*case.word(Bank::Dma, 4) != 0, failure == 1);

            // An outstanding reset blocks restart even after MAI is idle.
            // A healthy channel must also wait for the old MAI enable to drop.
            if !reconnect {
                case.io.get_mut().reconnect();
            }
            if failure != 0 {
                *case.word(Bank::Mai, 0) = 0;
            }
            case.clear();
            assert!(!case.start());
            let trial = case.trial();
            assert!(trial.starts == 0 && trial.resets == 0 && trial.words == 0);
            if failure == 0 {
                *case.word(Bank::Mai, 0) = 0;
                assert!(case.start() && case.trial().starts == 1 && case.stop());
            }
        }
    }
}

#[test]
fn notifications() {
    each_configuration(|case| {
        for reconnect in [false, true] {
            cancel_start_or_stop(case, reconnect);
            cancel_dma(case, reconnect);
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
