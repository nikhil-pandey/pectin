// SPDX-License-Identifier: MIT
//! Packet loss and retry matrix from tests/drivers/hdmi_audio_slot_test.cpp
//! at 2dd95007. The native harness retains the paired log and reconnect checks.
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

#[test]
fn packet_retries() {
    for port in [0, 1] {
        for chip in [0x53, 0x54] {
            for armed in [false, true] {
                for hz in [48_000, 44_100, 32_000, 96_000, 88_200, 192_000, 176_400] {
                    let mut case = Case::new(port, chip, armed, hz);
                    dropped_words(&mut case);
                    changed_owner(&mut case);
                    dropped_config(&mut case);
                    busy_slot(&mut case);
                    link_loss(&mut case);
                    pending_packet(&mut case);
                }
            }
        }
    }
}
