//! Compare each emulated access with an aligned instruction executed at EL0.
#![forbid(unsafe_code)]

use super::*;
use native::{read, set_code, write};

const RN: usize = 5;
const RS: usize = 6;
const RT: usize = 7;
const REGISTERS: u32 = ((RN as u32) << 5) | RT as u32;
const SOURCE: u32 = (RS as u32) << 16;
const FORMS: usize = 138;

#[derive(Clone, Copy, Default)]
struct Form {
    word: u32,
    aligned: u32,
    width: usize,
    stores: bool,
}

fn list_forms(forms: &mut [Form; FORMS]) -> usize {
    let mut count = 0;
    let mut add = |word: u32, aligned: u32, stores| {
        for size in 1..4 {
            if word & 0x3f80_0000 == 0x1980_0000 && size + ((word >> 22) & 3) >= 5 {
                continue; // No such LDAPURS.
            }
            let common = (size << 30) | REGISTERS;
            if count == FORMS {
                check(false, "number of forms");
                return;
            }
            forms[count] = Form {
                word: word | common,
                aligned: aligned | common,
                width: 1 << size,
                stores,
            };
            count += 1;
        }
    };
    for order in 0..4 {
        for op in 0..9 {
            let word = 0x3820_0000 | (order << 22) | SOURCE | (op << 12);
            add(word, word, true); // LDADD through LDUMIN, then SWP
        }
        let cas = 0x08a0_7c00 | ((order & 1) << 22) | ((order >> 1) << 15) | SOURCE;
        add(cas, cas, true);
    }
    add(0x089f_fc00, 0x089f_fc00, true); // STLR
    add(0x08df_fc00, 0x08df_fc00, false); // LDAR
    add(0x38bf_c000, 0x38bf_c000, false); // LDAPR
    for op in 0..4 {
        // STLUR, LDAPUR and LDAPURS compared with STUR and LDUR.
        add(0x1900_0000 | (op << 22), 0x3800_0000 | (op << 22), op == 0);
    }
    count
}

impl Form {
    fn unscaled(self) -> bool {
        self.word & 0x3f20_0c00 == 0x1900_0000
    }

    fn check(self, rng: &mut Random, at: usize, round: u32) {
        let address = user_page(NEXT) - 32 + at as u64;
        let reference = user_page(NEXT) + 64;
        let across = !at.is_multiple_of(self.width) && (at & 15) + self.width > 16;
        let offset = if self.unscaled() {
            (rng.next() % 512) as i64 - 256
        } else {
            0
        };
        let regs = if round % 8 == 7 { 31 } else { 0 };
        let word = self.word | (((offset as u32) & 511) << 12) | regs;
        let mut got = rng.frame();
        let mut old = rng.next();
        if round.is_multiple_of(3) {
            old |= 1 << (8 * self.width - 1);
        }
        if round.is_multiple_of(4) {
            got.x[RS] = old;
        }
        if round.is_multiple_of(5) {
            got.x[RS] = old.wrapping_add(1);
        }
        let mut want = got;
        // The widest word at offset 31 ends seven bytes past the comparison.
        let mut expected = [0; 32 + 7];
        for byte in &mut expected[..32] {
            *byte = rng.next() as u8;
        }
        let range = at..at + self.width;
        expected[range.clone()].copy_from_slice(&old.to_le_bytes()[..self.width]);
        write(DATA, PAGE - 32, &expected[..32]);
        write(NEXT, 64, &old.to_le_bytes());
        set_code(CODE, 0, &[self.aligned | regs, SVC]);
        want.x[RN] = reference;
        check(run(&mut want) == DONE, "aligned access");
        if !across {
            expected[range].copy_from_slice(&read::<8>(NEXT, 64)[..self.width]);
        }

        set_code(CODE, 0, &[word, SVC]);
        let tag = if round & 1 != 0 { rng.next() << 56 } else { 0 };
        got.x[RN] = address.wrapping_add_signed(-offset) | tag;
        want.x[RN] = got.x[RN];
        current().passed_on.store(0, Relaxed);
        let outcome = run(&mut got);
        if across && self.unscaled() {
            return; // Handled byte by byte.
        }
        let passed = current().passed_on.load(Relaxed);
        if across {
            check(
                outcome == BUS && passed == 1 && got.pc == USER,
                "access across 16 bytes",
            );
        } else {
            check(outcome == DONE && passed == 0, "unaligned access");
            check(
                got.pc == want.pc && got.cpsr == want.cpsr && got.x == want.x,
                "registers",
            );
        }
        check(read::<32>(DATA, PAGE - 32) == expected[..32], "memory");
    }

    fn access(self, rng: &mut Random, address: u64, frame: &mut Frame) -> u64 {
        set_code(CODE, 0, &[self.word, SVC]);
        *frame = rng.frame();
        frame.x[RN] = address;
        frame.x[RS] = 0x1111_1111_1111_1111;
        frame.x[RT] = 0x2222_2222_2222_2222;
        write(DATA, 0, &[0x11; 64]);
        current().passed_on.store(0, Relaxed);
        run(frame)
    }

    fn pages(self, rng: &mut Random, at: usize) {
        let address = user_page(DATA) + at as u64;
        // LDSET, maxima, minima and SWP write the same value.
        let same = (self.word & 0x3f20_8c00 == 0x3820_0000 && (self.word >> 12) & 7 >= 3)
            || self.word & 0x3f20_fc00 == 0x3820_8000;
        let visible = self.stores && !same;
        let changed = |page| read::<64>(page, 0) != [0x11; 64];
        let mut frame = Frame::default();
        reset_pages(NoAccess, Refuse);
        check(
            self.access(rng, address, &mut frame) == SEGV
                && current().far.load(Relaxed) == address
                && frame.pc == USER
                && !changed(DATA),
            "missing page",
        );
        reset_pages(NoAccess, PageIn);
        check(
            self.access(rng, address, &mut frame) == DONE && changed(DATA) == visible,
            "page brought in",
        );
        reset_pages(ReadOnly, Refuse);
        let expected = if self.stores { SEGV } else { DONE };
        check(
            self.access(rng, address, &mut frame) == expected && !changed(DATA),
            "read-only page",
        );
        reset_pages(ReadOnly, CopyOnWrite);
        write(COPY, 0, &[0x11; 64]);
        check(
            self.access(rng, address, &mut frame) == DONE
                && !changed(DATA)
                && changed(COPY) == visible,
            "copy-on-write",
        );
        reset_pages(Uncached, Refuse);
        check(
            self.access(rng, address, &mut frame) == BUS
                && current().passed_on.load(Relaxed) == 1
                && !changed(DATA),
            "uncached page",
        );

        // Remove access, make the page read-only, then force a private copy.
        let swaps = self.stores || (at & 7) + self.width > 8;
        for race in 1..=3 {
            reset_pages(ReadWrite, Refuse);
            RACE.store(race, Relaxed);
            write(COPY, 0, &[0x11; 64]);
            let outcome = self.access(rng, address, &mut frame);
            let refused = match race {
                1 => swaps,
                2 => self.stores,
                _ => false,
            };
            let expected = if refused { SEGV } else { DONE };
            check(
                outcome == expected && (RACE.load(Relaxed) == 0) == swaps && !changed(DATA),
                "page changed before the store",
            );
            check(
                race != 3 || changed(COPY) == visible,
                "copy-on-write before the store",
            );
        }
        RACE.store(0, Relaxed);
    }
}

fn passed_on(forms: &[Form], rng: &mut Random) {
    reset_pages(ReadWrite, Refuse);
    for word in [
        0x885f_fc00 | REGISTERS,                       // LDAXR
        0x885f_7c00 | REGISTERS,                       // LDXR
        0x8800_fc00 | SOURCE | REGISTERS,              // STLXR
        0x4820_7c00 | SOURCE | ((RN as u32) << 5) | 8, // CASP
    ] {
        set_code(CODE, 0, &[word]);
        let mut frame = rng.frame();
        frame.x[RN] = user_page(DATA) + 1;
        current().passed_on.store(0, Relaxed);
        check(
            native::alignment_fault(&mut frame) == -1 && current().passed_on.load(Relaxed) == 1,
            "exclusive access",
        );
    }
    for &form in forms {
        let mut frame = Frame::default();
        current().bound.store(1, Relaxed);
        current().translated.store(1, Relaxed);
        let outcome = form.access(rng, user_page(DATA) + 1, &mut frame);
        let passed = if form.unscaled() {
            outcome == DONE
        } else {
            outcome == BUS
                && current().passed_on.load(Relaxed) == 1
                && read::<64>(DATA, 0) == [0x11; 64]
        };
        check(passed, "translated thread");
        current().bound.store(0, Relaxed);
        current().translated.store(0, Relaxed);

        for address in [
            0xffff_fe00_08d8_0001,
            0x0080_0000_0000_0001,
            0x0000_8000_0000_0001,
            0xff80_0000_0000_0001,
            0x0000_7fff_ffff_ffff,
        ] {
            frame = rng.frame();
            frame.x[RN] = address;
            current().passed_on.store(0, Relaxed);
            set_code(CODE, 0, &[form.word]);
            check(
                native::alignment_fault(&mut frame) == -1 && current().passed_on.load(Relaxed) == 1,
                "kernel address",
            );
        }
        let address = native::reset_secret();
        let outcome = form.access(rng, address + 1, &mut frame);
        let (first, second) = native::secret_words();
        check(
            outcome == SEGV
                && first == 0x1111_1111_1111_1111
                && second == first
                && frame.x[RT] == 0x2222_2222_2222_2222,
            "memory of EL1",
        );
    }
}

pub(super) fn check_all(rng: &mut Random) {
    let mut forms = [Form::default(); FORMS];
    let count = list_forms(&mut forms);
    check(count == FORMS, "number of forms");
    let forms = &forms[..count];
    for &form in forms {
        for at in 0..32 {
            for round in 0..24 {
                form.check(rng, at, round);
            }
        }
    }
    for &form in forms {
        form.pages(rng, 1);
        form.pages(rng, 7);
    }
    passed_on(forms, rng);
}
