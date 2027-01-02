// SPDX-License-Identifier: MIT
//! Port of tests/drivers/record_loan_test.cpp.
use super::*;

fn empty<const N: usize>() -> Loan<N> {
    Loan {
        state: CLEAR,
        original_enabled: false,
        expected_enabled: false,
        token: 0,
        original: [0; N],
        expected: [0; N],
    }
}

// The same restrictions hold for clear and missing loans and for stale tokens.
fn reject_complete_operations<const N: usize>(
    loan: &mut Loan<N>,
    token: u32,
    words: &[u32; N],
    enabled: bool,
) {
    let mut out = words.map(|word| !word);
    assert!(!loan.saved(token, &mut out));
    for (i, word) in out.into_iter().enumerate() {
        assert_eq!(word, !words[i]);
        assert!(!loan.report_word(token, i, word));
    }
    assert!(!loan.matches(token, words, enabled));
    assert!(!loan.original_enabled(token));
    assert!(!loan.report_enabled(token, !enabled));
    assert!(!loan.finish(token, words, enabled));
}

fn verify<const N: usize>(
    loan: &Loan<N>,
    token: u32,
    original: &[u32; N],
    was_enabled: bool,
    expected: &[u32; N],
    enabled: bool,
) {
    let mut out = [0; N];
    assert!(loan.pending());
    assert_eq!(loan.original_enabled(token), was_enabled);
    assert!(loan.saved(token, &mut out));
    assert_eq!(&out, original);
    assert!(loan.matches(token, expected, enabled));
    assert!(!loan.matches(token, expected, !enabled));
}

fn cycle<const N: usize>(loan: &mut Loan<N>, token: u32, was_enabled: bool) {
    let original = core::array::from_fn(|i| u32::MAX.checked_div(i as u32).unwrap_or(0));
    let mut input = original;
    let mut expected = original;
    assert!(!loan.pending());
    assert!(!loan.retire_if_changed(token));
    assert!(!loan.finish_missing(token, true));
    reject_complete_operations(loan, token, &original, false);
    assert!(loan.capture(token, &input, was_enabled));
    input = input.map(|word| !word);
    assert!(!loan.capture(token, &input, !was_enabled));
    assert!(!loan.capture(!token, &input, !was_enabled));
    assert!(!loan.note_missing(token));
    assert!(!loan.note_missing(!token));
    assert!(!loan.retire_if_changed(token));
    assert!(!loan.finish_missing(token, true));
    assert!(!loan.report_word(token, N, 13));
    assert!(!loan.report_word(token, usize::MAX, 17));
    reject_complete_operations(loan, !token, &original, false);
    verify(loan, token, &original, was_enabled, &expected, false);

    // Every single-word foreign change must block completion.
    for (i, &word) in original.iter().enumerate() {
        expected[i] = !word;
        assert!(!loan.matches(token, &expected, false));
        assert!(!loan.finish(token, &expected, false));
        expected[i] = word;
        verify(loan, token, &original, was_enabled, &expected, false);
    }
    for (i, &word) in input.iter().enumerate() {
        assert!(loan.report_word(token, i, word));
        expected[i] = word;
        verify(loan, token, &original, was_enabled, &expected, false);
        assert!(!loan.finish(token, &original, was_enabled));
        assert!(!loan.finish(token, &expected, false));
    }
    assert!(loan.report_enabled(token, true));
    for (i, &word) in original.iter().enumerate() {
        assert!(!loan.report_word(token, i, word));
        verify(loan, token, &original, was_enabled, &expected, true);
    }
    assert!(!loan.finish(token, &expected, true));
    assert!(!loan.finish(token, &original, true));
    assert!(loan.report_enabled(token, false));
    for (i, &word) in original.iter().enumerate() {
        assert!(!loan.report_word(!token, i, word));
        verify(loan, token, &original, was_enabled, &expected, false);
        assert!(loan.report_word(token, i, word));
        expected[i] = word;
        verify(loan, token, &original, was_enabled, &expected, false);
        if i + 1 < N {
            assert!(!loan.finish(token, &expected, false));
            assert!(!loan.finish(token, &original, was_enabled));
        }
    }
    assert!(loan.report_enabled(token, !was_enabled));
    assert!(!loan.finish(token, &original, was_enabled));
    assert!(!loan.finish(token, &original, !was_enabled));
    assert!(loan.report_enabled(token, was_enabled));
    assert!(!loan.finish(token, &original, !was_enabled));
    reject_complete_operations(loan, !token, &original, was_enabled);
    verify(loan, token, &original, was_enabled, &original, was_enabled);
    assert!(loan.finish(token, &original, was_enabled));
    assert!(!loan.pending());
    reject_complete_operations(loan, token, &original, was_enabled);
}

#[test]
fn repeated_cycles() {
    let mut single = empty::<1>();
    cycle(&mut single, 0, true);
    cycle(&mut single, u32::MAX, false);
    assert!(!single.pending());
    let mut pair = empty::<2>();
    let mut larger = empty::<13>();
    for token in 0..32 {
        cycle(&mut pair, token, token % 2 == 0);
        cycle(&mut larger, !token, token % 2 != 0);
    }
}

#[test]
fn missing_and_retirement() {
    let mut loan = empty();
    let original = [17, 18, 19];
    assert!(loan.capture(2, &original, true));
    assert!(loan.retire_if_changed(1));
    assert!(!loan.pending());
    assert!(!loan.retire_if_changed(2));
    assert!(loan.capture(1, &original, true));
    reject_complete_operations(&mut loan, 2, &original, false);
    verify(&loan, 1, &original, true, &original, false);
    assert!(loan.retire_if_changed(0));

    // A missing record must never expose the previous snapshot.
    assert!(loan.note_missing(0));
    for _ in 0..4 {
        assert!(!loan.finish_missing(0, false));
        assert!(!loan.finish_missing(1, true));
        assert!(!loan.note_missing(1));
        assert!(!loan.note_missing(0));
        assert!(!loan.capture(0, &original, false));
        assert!(!loan.capture(1, &original, false));
        assert!(!loan.retire_if_changed(0));
        reject_complete_operations(&mut loan, 0, &original, false);
        assert!(loan.pending());
    }
    assert!(loan.finish_missing(0, true));
    assert!(!loan.finish_missing(0, true));
    assert!(!loan.pending());
    assert!(loan.note_missing(u32::MAX));
    assert!(loan.retire_if_changed(0));
    assert!(!loan.pending());
    assert!(!loan.finish_missing(u32::MAX, true));
}

const ORIGINAL: [u32; 4] = [10, 20, 30, 40];
const PAYLOAD: [u32; 4] = [1, 2, 3, 4];

// Each call models a serialized interval. Conditions change only between calls.
struct Caller {
    loan: Loan<4>,
    words: [u32; 4],
    token: u32,
    enabled: bool,
    available: bool,
    authorized: bool,
    busy: bool,
    admitting: bool,
    in_flight: u32,
    reject_word: usize,
    reject_enable: bool,
    writes: u32,
    publications: u32,
}

impl Caller {
    fn new() -> Self {
        Self {
            loan: empty(),
            words: ORIGINAL,
            token: 7,
            enabled: true,
            available: true,
            authorized: true,
            busy: false,
            admitting: false,
            in_flight: 0,
            reject_word: ORIGINAL.len(),
            reject_enable: false,
            writes: 0,
            publications: 0,
        }
    }

    fn ready(&self) -> bool {
        self.available && self.authorized && !self.busy && !self.admitting && self.in_flight == 0
    }

    fn replace(&mut self, target: [u32; 4], publish: bool) -> bool {
        if !self.ready() || !self.loan.matches(self.token, &self.words, self.enabled) {
            return false;
        }
        if self.enabled {
            self.enabled = false;
            self.writes += 1;
            assert!(self.loan.report_enabled(self.token, false));
        }
        for (i, word) in target.into_iter().enumerate() {
            if self.words[i] == word {
                continue;
            }
            if i == self.reject_word {
                return false;
            }
            assert!(!self.enabled);
            self.words[i] = word;
            self.writes += 1;
            assert!(self.loan.report_word(self.token, i, word));
        }
        if publish {
            if self.reject_enable {
                return false;
            }
            assert_eq!(self.words, target);
            self.enabled = true;
            self.writes += 1;
            self.publications += 1;
            assert!(self.loan.report_enabled(self.token, true));
        }
        true
    }

    fn start(&mut self) -> bool {
        if self.loan.pending() || !self.ready() {
            return false;
        }
        let was_enabled = self.enabled;
        if self.enabled {
            self.enabled = false;
            self.writes += 1;
        }
        assert!(self.loan.capture(self.token, &self.words, was_enabled));
        self.admitting = self.replace(PAYLOAD, true);
        self.admitting
    }

    fn stop(&mut self) {
        self.admitting = false;
    }

    fn restore(&mut self) -> bool {
        let mut target = [0; 4];
        if !self.ready() || !self.loan.saved(self.token, &mut target) {
            return false;
        }
        self.replace(target, self.loan.original_enabled(self.token))
            && self.loan.finish(self.token, &self.words, self.enabled)
    }

    fn expect_delay(&mut self) {
        let before = self.writes;
        assert!(!self.restore());
        assert!(!self.start());
        assert_eq!(self.writes, before);
        assert!(self.loan.pending());
    }
}

#[test]
fn rejected_changes() {
    for i in 0..ORIGINAL.len() {
        let mut caller = Caller::new();
        caller.reject_word = i;
        assert!(!caller.start());
        assert!(!caller.admitting && !caller.enabled && caller.publications == 0);
        verify(
            &caller.loan,
            caller.token,
            &ORIGINAL,
            true,
            &caller.words,
            false,
        );
        for (j, word) in caller.words.into_iter().enumerate() {
            assert_eq!(word, if j < i { PAYLOAD[j] } else { ORIGINAL[j] });
        }
        assert!(!caller.start());
        assert!(caller.restore());
        assert!(caller.enabled && caller.words == ORIGINAL);

        caller.reject_word = ORIGINAL.len();
        assert!(caller.start());
        assert!(caller.enabled && caller.words == PAYLOAD);
        caller.stop();
        caller.reject_word = i;
        assert!(!caller.restore());
        assert!(!caller.enabled && caller.publications == 2);
        verify(
            &caller.loan,
            caller.token,
            &ORIGINAL,
            true,
            &caller.words,
            false,
        );
        for (j, word) in caller.words.into_iter().enumerate() {
            assert_eq!(word, if j < i { ORIGINAL[j] } else { PAYLOAD[j] });
        }
        caller.expect_delay();
        caller.reject_word = ORIGINAL.len();
        caller.reject_enable = true;
        assert!(!caller.restore());
        verify(
            &caller.loan,
            caller.token,
            &ORIGINAL,
            true,
            &ORIGINAL,
            false,
        );
        assert!(!caller.enabled && caller.words == ORIGINAL);
        caller.expect_delay();
        caller.reject_enable = false;
        assert!(caller.restore());
        assert!(caller.enabled && caller.publications == 3 && !caller.loan.pending());
    }
}

#[test]
fn delayed_return() {
    let mut caller = Caller::new();
    assert!(caller.start());
    caller.expect_delay();
    caller.in_flight = 1;
    caller.stop();
    assert!(!caller.admitting && caller.loan.pending() && caller.enabled);
    caller.expect_delay();
    caller.in_flight = 0;
    for _ in 0..4 {
        caller.busy = true;
        caller.expect_delay();
        caller.busy = false;
        caller.available = false;
        caller.expect_delay();
        caller.available = true;
        caller.authorized = false;
        caller.expect_delay();
        caller.authorized = true;
    }
    for i in 0..caller.words.len() {
        caller.words[i] = !caller.words[i];
        caller.expect_delay();
        caller.words[i] = !caller.words[i];
    }
    caller.enabled = false;
    caller.expect_delay();
    caller.enabled = true;
    assert!(caller.restore());
    assert!(caller.words == ORIGINAL && caller.enabled);
    assert!(caller.start());
    caller.stop();
    caller.token += 1;
    caller.expect_delay();
    assert!(caller.loan.retire_if_changed(caller.token));
    assert!(!caller.loan.pending() && caller.words == PAYLOAD && caller.enabled);

    let mut initially_off = Caller::new();
    initially_off.enabled = false;
    assert!(initially_off.start());
    initially_off.stop();
    assert!(initially_off.restore());
    assert!(!initially_off.enabled && initially_off.words == ORIGINAL);
    assert_eq!(initially_off.publications, 1);
}
