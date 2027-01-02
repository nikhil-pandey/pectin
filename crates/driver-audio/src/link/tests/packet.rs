// SPDX-License-Identifier: MIT
//! Packet loss and retry matrix from tests/drivers/hdmi_audio_slot_test.cpp
//! at 2dd95007 and b836665d. Formatted restore checks at d98e877e.
use super::{AUDIO, Bank, CONFIG, Case, ENABLE, HPD, RATE, SCHEDULER, SLOT, VCO};

fn dropped_words(case: &mut Case) {
    for word in 1..=9 {
        case.reset();
        case.trial().drop_word = word;
        assert!(!case.start() && case.trial().starts == 0 && !case.pending());
        assert_eq!(case.trial().words, word + 9);
        assert_eq!(u32::from(case.armed), case.trial().arms);
        case.original();

        case.reset();
        assert!(case.start());
        case.clear();
        case.trial().drop_word = word;
        assert!(
            !case.stop() && case.pending() && case.trial().words == word && case.trial().arms == 0
        );
        assert_eq!(*case.word(Bank::Hdmi, CONFIG) & SLOT, 0);
        case.clear();
        assert!(
            case.stop() && case.trial().resets == 0 && case.trial().words == 9 && !case.pending()
        );
        case.original();

        // The clock moved while reading the parked snapshot.
        case.reset();
        case.trial().clock_on_read = word + 9;
        assert!(
            !case.start()
                && case.trial().words == 0
                && case.trial().starts == 0
                && case.trial().arms == 0
        );
        assert_eq!(case.pending(), case.armed);
        case.invalidate();
        assert!(case.stop() && !case.pending());
    }
}

fn changed_owner(case: &mut Case) {
    for foreign in 0..4 {
        case.reset();
        assert!(case.start());
        match foreign {
            0 => *case.word(Bank::Hdmi, CONFIG) &= !SLOT,
            1 => *case.word(Bank::Hdmi, CONFIG) &= !ENABLE,
            2 => *case.word(Bank::Rate, RATE) ^= 1,
            _ => *case.word(Bank::Phy, VCO) ^= 1,
        }
        case.clear();
        assert!(!case.stop_transport() && case.trial().other_writes == 0 && case.pending());
        assert!(!case.start() && case.trial().other_writes == 0 && case.trial().starts == 0);
        case.invalidate();
        assert!(case.stop() && case.trial().other_writes == 0 && !case.pending());
    }
    for poll in [1, 2] {
        case.reset();
        case.trial().change_on_poll = poll;
        assert!(
            !case.start()
                && case.trial().words == 0
                && case.trial().arms == 0
                && case.trial().starts == 0
        );
        assert_eq!(case.pending(), poll == 2 || case.armed);
        case.invalidate();
        assert!(case.stop() && !case.pending());
    }
    for during_stop in [false, true] {
        case.reset();
        if during_stop {
            assert!(case.start());
        }
        case.clear();
        case.trial().corrupt_after = 9;
        let succeeded = if during_stop {
            case.stop()
        } else {
            case.start()
        };
        assert!(!succeeded);
        assert!(case.trial().arms == 0 && case.trial().starts == 0 && case.pending());
        case.clear();
        assert!(!case.start() && case.trial().other_writes == 0);
        case.invalidate();
        assert!(case.stop() && case.trial().other_writes == 0);
    }
}

fn dropped_config(case: &mut Case) {
    case.reset();
    case.trial().drop_config = 2;
    assert!(!case.start() && case.trial().starts == 0 && !case.pending());
    case.original();

    case.reset();
    assert!(case.start());
    case.clear();
    case.trial().drop_config = 1;
    assert!(
        !case.stop_transport()
            && case.trial().words == 0
            && !case.session.slot.quiesced
            && case.pending()
    );
    assert!(!case.start() && case.trial().configs == 1 && case.trial().resets == 1);
    case.invalidate();
    assert!(case.stop() && !case.pending());

    if case.armed {
        case.reset();
        case.trial().drop_config = 1;
        assert!(!case.start() && case.trial().words == 0 && case.trial().starts == 0);
        case.original();

        case.reset();
        assert!(case.start());
        case.clear();
        case.trial().drop_config = 2;
        assert!(
            !case.stop() && case.trial().words == 9 && case.pending() && case.trial().arms == 0
        );
        case.clear();
        assert!(case.stop() && case.trial().resets == 0 && !case.pending());
        case.original();
    }
}

fn busy_slot(case: &mut Case) {
    case.reset();
    case.trial().refuse_active = true;
    assert!(!case.start() && case.trial().starts == 0 && case.trial().sleeps == 100);
    case.original();

    case.reset();
    assert!(case.start());
    case.clear();
    case.trial().change_on_poll = 1;
    assert!(!case.stop() && case.trial().words == 0 && case.trial().arms == 0);
    case.invalidate();
    assert!(case.stop() && case.trial().words == 0);

    case.reset();
    case.trial().busy = 101;
    assert!(!case.start() && case.trial().words == 0 && !case.session.owned);
    case.original();

    case.reset();
    case.trial().change_clock_on_acquire = true;
    assert!(!case.start() && case.trial().words == 0 && !case.session.owned);
    assert_eq!(case.pending(), case.armed);
    *case.word(Bank::Rate, RATE) ^= 1;
    if case.armed {
        *case.word(Bank::Packet, AUDIO) ^= 1;
        let changed = case.snapshot();
        assert!(!case.stop() && !case.start() && case.snapshot() == changed);
        *case.word(Bank::Hdmi, CONFIG) |= SLOT;
        let rearmed = case.snapshot();
        assert!(case.stop() && case.trial().words == 0 && case.snapshot() == rearmed);
    } else {
        assert!(case.stop() && case.trial().words == 0);
        case.original();
    }
}

fn link_loss(case: &mut Case) {
    for register in [HPD, SCHEDULER] {
        case.reset();
        assert!(case.start());
        let saved = *case.word(Bank::Hdmi, register);
        *case.word(Bank::Hdmi, register) = 0;
        assert!(!case.stop_transport() && !case.session.slot.quiesced);
        *case.word(Bank::Hdmi, register) = saved;
        *case.word(Bank::Packet, AUDIO) ^= 1;
        let changed = case.snapshot();
        case.clear();
        assert!(
            !case.stop()
                && !case.start()
                && case.trial().words == 0
                && case.trial().resets == 0
                && case.snapshot() == changed
        );
        case.invalidate();
        assert!(case.stop() && case.snapshot() == changed);
    }
}

fn pending_packet(case: &mut Case) {
    // Successful transport stop from hdmi_audio_slot_test.cpp at 5f8d7918.
    case.reset();
    assert!(case.start() && case.pending());
    assert!(case.stop_transport() && !case.io.get_mut().locked && !case.pending());
    case.original();

    case.reset();
    case.trial().fail_dma = true;
    case.trial().busy_on_dma_error = 100;
    assert!(!case.start() && case.pending() && !case.session.owned);
    case.clear();
    assert!(case.stop() && case.trial().resets == 0 && case.trial().words == 9);
    case.original();

    case.reset();
    assert!(case.start());
    case.clear();
    case.trial().busy = 100;
    assert!(!case.stop() && case.pending());
    case.clear();
    assert!(case.start() && case.trial().starts == 1 && case.trial().words == 18);
    assert!(case.stop());
    case.original();

    // A changed word, enable flag, packet bank or clock blocks the retry.
    for change in 0..12 {
        case.reset();
        assert!(case.start());
        case.clear();
        case.trial().busy = 100;
        assert!(!case.stop());
        match change {
            0..=8 => *case.word(Bank::Packet, AUDIO + 4 * change) ^= 1,
            9 => *case.word(Bank::Hdmi, CONFIG) |= SLOT,
            10 => *case.word(Bank::Hdmi, CONFIG) &= !ENABLE,
            _ => *case.word(Bank::Rate, RATE) ^= 1,
        }
        let snapshot = case.snapshot();
        case.clear();
        assert!(!case.stop() && !case.start() && case.pending());
        assert!(
            case.trial().words == 0
                && case.trial().resets == 0
                && case.trial().starts == 0
                && case.snapshot() == snapshot
        );
        case.invalidate();
        assert!(case.stop() && !case.pending() && case.snapshot() == snapshot);
    }

    case.reset();
    assert!(case.start());
    case.clear();
    case.trial().busy = 100;
    assert!(
        case.stop_transport() && !case.session.owned && !case.session.dma_stuck && case.pending()
    );
    case.clear();
    assert!(case.start() && case.stop_transport() && !case.pending());
    case.original();

    case.reset();
    assert!(case.start());
    case.clear();
    case.trial().stuck = true;
    case.trial().busy = 100;
    assert!(!case.stop_transport() && case.session.dma_stuck && case.pending());
    case.clear();
    assert!(!case.stop_transport() && !case.pending() && !case.start());
    case.original();
}

fn replaced_packet(case: &mut Case) {
    // Interference before the first return must not even clear the flag.
    for word in 0..9 {
        case.reset();
        assert!(case.start());
        *case.word(Bank::Packet, AUDIO + 4 * word) ^= 1;
        case.clear();
        assert!(
            !case.stop_transport() && case.trial().other_writes == 0 && case.trial().resets == 1
        );
        assert!(!case.stop() && !case.start() && case.trial().other_writes == 0);
        case.invalidate();
        case.io.get_mut().reconnect();
        assert!(case.stop() && case.trial().other_writes == 0 && !case.pending());
    }

    // The same EDID on a fresh connection is still a different owner.
    for reconnect in [false, true] {
        case.reset();
        assert!(case.start());
        case.clear();
        case.trial().busy = 100;
        assert!(!case.stop() && case.pending());
        case.invalidate();
        if reconnect {
            case.io.get_mut().reconnect();
        }
        let snapshot = case.snapshot();
        case.clear();
        case.trial().changed = true;
        assert!(case.stop() && !case.pending());
        let trial = case.trial();
        assert!(trial.stale == 0 && trial.words == 0 && trial.polls == 0);
        assert_eq!(case.snapshot(), snapshot);
    }
}

fn restore_timeout(case: &mut Case) {
    for busy in [0, 99, 100, 101, 102] {
        case.reset();
        assert!(case.start());
        case.clear();
        case.trial().busy = busy;
        assert_eq!(case.stop(), busy < 100);
        assert_eq!(case.pending(), busy >= 100);
        assert_eq!(case.trial().polls, (busy + 1).min(100));
        assert_eq!(case.trial().sleeps, busy.min(100));
        if busy < 100 {
            // A clean return leaves the paired startup report untouched.
            case.paired_line();
            assert_eq!(case.trial().words, 9);
            case.original();
            continue;
        }
        assert_eq!(case.trial().words, 0);
        let line = case.paired_line();
        assert_eq!(
            line.format,
            c"[pectin:audio] firmware audio InfoFrame restore timed out, status=0x%08x\n"
        );
        assert_eq!(line.words, [0x14]);
        assert!(
            line.rendered
                .contains("restore timed out, status=0x00000014")
        );
        case.clear();
        case.trial().busy = 200;
        assert!(!case.stop() && !case.start());
        let trial = case.trial();
        assert!(trial.words == 0 && trial.starts == 0 && trial.resets == 0 && trial.polls == 200);
        assert!(case.pending() && !case.session.owned);
        case.clear();
        assert!(case.stop() && !case.pending());
        let trial = case.trial();
        assert!(trial.words == 9 && trial.resets == 0 && trial.starts == 0);
        case.original();
        assert!(case.stop() && case.trial().words == 9);
        case.clear();
        assert!(case.start() && case.stop());
    }
}

#[test]
fn packet_retries() {
    // The first slot case at 99165f7d fails all three lock allocations.
    let mut case = Case::new(0, 0x53, true, 48_000);
    case.lock.available = false;
    case.reset();
    let untouched = case.snapshot();
    assert!(!case.start() && !case.stop() && !case.stop_transport());
    assert_eq!(case.snapshot(), untouched);
    assert!(!case.io.get_mut().locked);

    super::each_configuration(|case| {
        dropped_words(case);
        changed_owner(case);
        dropped_config(case);
        busy_slot(case);
        link_loss(case);
        pending_packet(case);
        replaced_packet(case);
        restore_timeout(case);
    });
}
