// SPDX-License-Identifier: MIT
//! Cancellation rows from tests/drivers/hdmi_audio_slot_test.cpp at 2f070245.
//! DMA notification and reset cases at b836665d. Fault reports at e2cc3ae1.
use super::{Bank, Case, Event, Registers, Report, Trial, each_configuration};
use crate::link::diagnostics::{self, Shape};

impl Case {
    fn fault(&mut self, active: bool) -> bool {
        diagnostics::fault(&self.io, active, || self.running.state);
        let line = self.paired_line();
        match line.shape {
            Shape::Channel => {
                assert_eq!(line.format, c"[pectin:audio] DMA10 fault CS=%08x CB=%08x DEBUG=%08x TI=%08x SRC=%08x SRCI=%08x LEN=%08x NEXT=%08x\n");
                assert_eq!(line.words.len(), 8);
                false
            }
            Shape::Stream => {
                assert_eq!(line.format, c"[pectin:audio] HDMI%u fault MAI_CTL=%08x THR=%08x FMT=%08x SMP=%08x PACKET_STATUS=%08x\n");
                assert_eq!(line.words.len(), 6);
                true
            }
            _ => panic!("wrong transport diagnostic"),
        }
    }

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
            // UncachedDmaRegion::valid from the activation cases at 4c99a0bf.
            assert_ne!(case.physical, 0);
            assert_eq!(*case.word(Bank::Dma, 4) != 0, failure == 1);

            // An outstanding reset blocks restart even after MAI is idle.
            // A healthy channel must also wait for the old MAI enable to drop.
            if !reconnect {
                case.reconnect_sink(|| {});
                assert_eq!(case.io.generation(), 5);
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

fn interrupted_fault(case: &mut Case, reconnect: bool) {
    // The eight DMA words must be captured even when the link changes.
    // The following two presence and five stream reads each require a guard.
    for step in 1..=15 {
        case.reset();
        assert!(case.start());
        case.inject(Event::Fault, step, reconnect, 0);
        assert!(!case.fault(true));
        let trial = case.trial();
        assert!(trial.changed && trial.stale == 0 && trial.hits == step.max(8));
        assert!(case.stop() && case.trial().stale == 0);
    }
}

fn transport_report(case: &mut Case) {
    for active in [false, true] {
        case.reset();
        assert!(case.start());
        case.inject(Event::Fault, 16, false, 0);
        assert_eq!(case.fault(active), active);
        let trial = case.trial();
        assert!(!trial.changed && trial.hits == if active { 15 } else { 8 });
        let expected = if active {
            "fault MAI_CTL="
        } else {
            "DMA10 fault"
        };
        assert!(case.paired_line().rendered.contains(expected));
        case.clear();
        assert!(case.stop());
    }
    for offset in [4, 0] {
        case.reset();
        *case.word(Bank::Dma, offset) = 1;
        case.trial().transient = true;
        let mut report = Report::default();
        assert!(!case.start_report(&mut report));
        let trial = case.trial();
        assert!(trial.starts == 0 && trial.words == 0 && trial.dma_reads == 3);
        assert_eq!(report.fault.cb, u32::from(offset == 4));
        assert_eq!(report.fault.cs, u32::from(offset == 0));
        let line = case.paired_line();
        assert_eq!(line.format, c"[pectin:audio] start rejected: DMA10 busy or faulted, CS=0x%08x CB=0x%08x DEBUG=0x%08x\n");
        assert_eq!(line.words[0], u32::from(offset == 0));
        assert_eq!(line.words[1], u32::from(offset == 4));
        let expected = if offset == 4 {
            "CB=0x00000001"
        } else {
            "CS=0x00000001"
        };
        assert!(line.rendered.contains(expected));
    }
    case.reset();
    case.trial().fail_dma = true;
    let mut report = Report::default();
    assert!(!case.start_report(&mut report) && case.trial().starts == 1);
    assert!(!case.session.owned && !case.session.dma_stuck);
    let trial = case.trial();
    assert!(trial.dma_reads == 100 && trial.pauses == 100);
    assert_eq!(report.fault.cs, 0x400);
    let timeout = case.paired_line();
    assert_eq!(
        timeout.format,
        c"[pectin:audio] start rejected: DMA10 did not start, CS=0x%08x CB=0x%08x DEBUG=0x%08x\n"
    );
    assert_eq!(timeout.words[0], 0x400);
    assert!(timeout.rendered.contains("CS=0x00000400"));
}

#[test]
fn notifications() {
    each_configuration(|case| {
        for reconnect in [false, true] {
            cancel_start_or_stop(case, reconnect);
            cancel_dma(case, reconnect);
            interrupted_fault(case, reconnect);
        }
        transport_report(case);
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
