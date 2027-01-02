//! Sampling and swap cases from tests/drivers/scanout_host_test.cpp.
use super::{Awaited, Picture, Receipts, Samples, channel, over, sleep_us, span, woke};

mod frame;
mod hdr;
mod planes;
mod stats;

// Model XNU's cached screen width independently of the operation constants.
#[test]
fn text_console() {
    struct Kernel {
        columns: u32,
        video: u32,
        cleared: u32,
        acquired: bool,
        enabled: bool,
        requests: u32,
    }

    impl Kernel {
        fn request(&mut self, screen: Option<u32>, operation: u32) {
            self.requests += 1;
            if let Some(columns) = screen {
                self.video = columns;
            }
            if operation == 5 {
                self.acquired = false;
                self.enabled = false;
            }
            if operation == 4 && !self.acquired {
                self.acquired = true;
                self.enabled = true;
                self.columns = self.video;
                self.cleared += 1;
            }
        }
    }

    let mut kernel = Kernel {
        columns: 240,
        video: 240,
        cleared: 0,
        acquired: true,
        enabled: true,
        requests: 0,
    };
    let console = super::TextConsole::new();
    console.stop(|op| kernel.request(None, op));
    assert!(kernel.requests == 0 && kernel.enabled);
    console.move_to(320, |screen, op| kernel.request(screen, op));
    assert!(kernel.enabled && kernel.columns == 320 && kernel.cleared == 1);
    console.move_to(135, |screen, op| kernel.request(screen, op));
    assert!(kernel.enabled && kernel.columns == 135 && kernel.cleared == 2);
    console.stop(|op| kernel.request(None, op));
    assert!(!kernel.enabled);
    let before = kernel.requests;
    console.stop(|op| kernel.request(None, op));
    assert_eq!(kernel.requests, before);
}

#[test]
fn desktop_pointer_word() {
    for revision in [0, 0x000c_0000] {
        assert_eq!(super::pointer_word(0x4900_c007 | revision), 5);
        assert_eq!(super::pointer_word(0x5200_4007 | revision), 6);
    }
}

#[test]
fn compositing() {
    for alpha in 0..=255 {
        for dst in 0..=255 {
            for src in 0..=255 {
                let expected = src + (dst * (255 - alpha) + 127) / 255;
                assert_eq!(channel(src, dst, 255 - alpha), expected.min(255));
            }
        }
    }
    assert_eq!(over(0x0001_0203, 0x4011_2233), 0x4011_2233);
    assert_eq!(over(0x8001_0203, 0xff02_0406), 0xff02_0406);
    assert_eq!(over(0x80f0_4021, 0xffff_ffff), 0xffff_bfa0);

    for input in 1..=192 {
        for output in 1..=192 {
            let mut samples = Samples::new(input, output);
            for i in 0..output {
                assert_eq!(samples.index, i * input / output);
                samples.advance();
            }
        }
    }
}

#[test]
fn cursor_scaling() {
    for size in [64, 85, 128, 192, 230, 256, 512] {
        for skip in 0..size {
            let part = span(128, size, skip, size - skip);
            assert!(part.offset + part.axis.input <= 128);
            assert_eq!(part.axis.output, size - skip);
            if size == 128 || size == 64 {
                assert_eq!(part.offset, skip * (128 / size));
                continue;
            }
            // Clipping must preserve the sampling position to within 1/64 of a pixel.
            let phase = |bits: u32| ((bits ^ 64) as i32 - 64) * 1024;
            let start = (part.offset * 65536) as i32 + phase(part.axis.phase);
            let full = span(128, size, 0, size);
            let expected = phase(full.axis.phase) + (skip * full.axis.increment) as i32;
            assert!(start <= expected && expected - start < 1024);
        }
    }
}

#[test]
fn flip_wait() {
    // The list switches shortly after the frame interrupt.
    for frame in [6944, 8333, 16667] {
        for lag in [1, 300, 1500] {
            let start = 1000;
            let mut now = start;
            let mut left = 0;
            while now < frame + lag {
                let interrupt = (now / frame + 1) * frame;
                let timeout = now + sleep_us(left, 45_000 - (now - start));
                now = interrupt.min(timeout);
                left = woke(left, interrupt <= timeout);
            }
            assert!((frame + lag..frame + lag + 200).contains(&now));
        }
    }
    assert_eq!(sleep_us(0, 45_000), 20_000);
    assert_eq!(sleep_us(0, 50), 50);
    let mut left = woke(0, true);
    for _ in 0..10 {
        assert_eq!(sleep_us(left, 45_000), 200);
        assert_eq!(sleep_us(left, 50), 50);
        left = woke(left, false);
    }
    assert_eq!(sleep_us(left, 45_000), 20_000);
}

#[test]
fn receipts() {
    const POLL: u64 = 0x8000_0001;
    const EMPTY: Receipts = Receipts {
        issued: 0,
        accepted: 0,
        history: 0,
        open: false,
    };
    let mut client = EMPTY;
    assert!(!client.ready(0, 1) && !client.ready(0, POLL));
    assert_eq!(client.begin(), 1);
    assert_eq!(client.begin(), 0);
    assert!(!client.claim(0) && !client.claim(2) && !client.claim(0x1_0000_0001));
    assert!(client.claim(1));
    client.complete(1);
    assert!(client.ready(1, 1) && !client.ready(0x1_0000_0001, POLL));
    assert!(!client.ready(1, 0x1_0000_0001));
    assert!(!client.claim(1));
    assert_eq!(client.begin(), 2);
    assert!(!client.claim(1) && client.claim(2));
    assert!(!client.ready(2, POLL) && client.ready(1, POLL));
    assert_eq!(client.begin(), 3);
    assert!(client.claim(3));
    client.complete(3);
    assert!(!client.ready(1, 1) && client.ready(1, 0x8000_0000));
    for ticket in 4..=18 {
        assert_eq!(client.begin(), ticket);
        client.open = false; // SwapReceipts::cancel_all
        assert!(!client.ready(ticket.into(), POLL));
    }
    assert!(client.ready(3, POLL) && !client.ready(1, POLL));
    assert_eq!(client.begin(), 19);
    assert!(!client.ready(3, POLL) && client.ready(3, 1));

    let mut wrap = Receipts {
        issued: u32::MAX,
        accepted: u32::MAX,
        history: u16::MAX,
        open: false,
    };
    assert_eq!(wrap.begin(), 1);
    assert!(!wrap.ready(u32::MAX.into(), POLL) && !wrap.ready(1, POLL));
    wrap.complete(u32::MAX);
    assert_eq!((wrap.accepted, wrap.history), (0, 0));

    // A cursor swap overtakes the desktop swap.
    let mut overlap = EMPTY;
    assert_eq!(overlap.begin(), 1);
    assert!(overlap.claim(1));
    assert_eq!(overlap.begin(), 2);
    assert!(!overlap.ready(1, POLL) && !overlap.ready(2, POLL));
    assert!(overlap.claim(2));
    overlap.complete(2);
    assert!(overlap.ready(2, POLL) && !overlap.ready(1, POLL));
    overlap.complete(1);
    assert!(overlap.ready(1, POLL) && overlap.ready(2, POLL));
    assert_eq!(overlap.accepted, 2);
}

const EMPTY_SWAPS: Awaited = Awaited {
    pictures: [Picture {
        ticket: 0,
        surface: 0,
        displays: 0,
    }; 8],
    count: 0,
    issued: 0,
};

#[test]
fn awaited_swaps() {
    let mut swaps = EMPTY_SWAPS;
    assert_eq!(swaps.open(0), 0);
    assert!(!swaps.defer(7, 0));
    assert_eq!(swaps.close(1), None);
    let first = swaps.open(7);
    let second = swaps.open(7);
    assert!(first != 0 && second != 0 && first != second);
    assert!(swaps.defer(7, 0) && !swaps.defer(6, 0));
    let next = swaps.open(6);
    assert!(!swaps.waiting(first) && swaps.waiting(second));
    assert!(!swaps.waiting(next) && !swaps.waiting(0));
    assert_eq!(swaps.close(first), Some(0));
    assert_eq!(swaps.close(first), None);
    assert_eq!(swaps.close(second), Some(1));
    assert!(!swaps.defer(7, 0) && !swaps.waiting(second));
    assert!(swaps.defer(6, 0) && swaps.defer(6, 0));
    assert_eq!(swaps.close(next), Some(1));
    assert_eq!(swaps.count, 0);
    let mut tickets = [0; 8];
    for ticket in &mut tickets {
        *ticket = swaps.open(5);
        assert_ne!(*ticket, 0);
    }
    assert_eq!(swaps.open(5), 0);
    assert!(swaps.defer(5, 0));
    for ticket in tickets {
        assert_eq!(swaps.close(ticket), Some(u32::from(ticket == tickets[7])));
    }
    swaps.issued = u32::MAX;
    assert_eq!(swaps.open(5), 1);

    // Each display remembers its own swap, even when the surface is mirrored.
    let mut two = EMPTY_SWAPS;
    let one = two.open(3);
    let other = two.open(4);
    let mirrored = two.open(5);
    assert_eq!(two.displays(3), Some(0));
    assert!(two.defer(3, 0) && two.defer(4, 1));
    assert!(two.defer(5, 0) && two.defer(5, 1));
    assert_eq!(two.displays(3), Some(1));
    assert_eq!(two.displays(4), Some(2));
    assert_eq!(two.displays(5), Some(3));
    assert_eq!(two.displays(9), None);
    let newer = two.open(3);
    assert_eq!(two.displays(3), Some(1));
    assert!(!two.waiting(newer));
    let mut swapped = 1;
    assert!(two.close_into(one, &mut swapped) && swapped == 1);
    assert_eq!(two.displays(3), Some(0));
    assert!(two.close_into(other, &mut swapped) && swapped == 2);
    assert!(two.close_into(mirrored, &mut swapped) && swapped == 3);
    assert!(two.close_into(newer, &mut swapped) && swapped == 0);
}

#[test]
fn surface_displays() {
    use super::{Surface, SurfaceDisplays};

    let mut known = SurfaceDisplays {
        surfaces: [const {
            Surface {
                surface: 0,
                display: 0,
                swaps: 0,
                last_use: 0,
            }
        }; 16],
        clock: 0,
    };
    let unknown = u32::MAX;
    known.swapped(0, 0);
    assert_eq!(known.find(0), unknown);
    assert_eq!(known.find(7), unknown);
    for i in 1..=5 {
        known.swapped(7, 0);
        known.swapped(8, 1);
        assert_eq!(known.find(7), if i < 3 { unknown } else { 0 });
        assert_eq!(known.find(8), if i < 3 { unknown } else { 1 });
    }
    known.swapped(7, 1);
    assert_eq!(known.find(7), unknown);
    known.swapped(7, 1);
    known.swapped(7, 1);
    assert_eq!((known.find(7), known.find(8)), (1, 1));
    for i in 0..20 {
        known.swapped(9, i % 2);
        assert_eq!(known.find(9), unknown);
    }
    for i in 0..100 {
        known.swapped(100 + i, 0);
        known.swapped(7, 1);
        assert_eq!(known.find(7), 1);
    }
    assert_eq!(known.find(8), unknown);

    // Keep all relative ages intact as the next two swaps wrap the clock.
    let shift = u32::MAX - 1 - known.clock;
    for slot in &mut known.surfaces {
        slot.last_use = slot.last_use.wrapping_add(shift);
    }
    known.clock += shift;
    for i in 0..40 {
        known.swapped(300 + i, 0);
        known.swapped(7, 1);
        assert_eq!(known.find(7), 1);
    }
}

fn displays() -> super::Displays {
    use super::{Colors, Display, Displays, Matrix};

    let fresh = || Display {
        from: [Matrix::IDENTITY; 2],
        client: 0,
        colors: Colors::DEFAULT,
        id: 0,
        surface: 0,
        shown: 0,
        change: 0,
        since: 0,
    };
    Displays {
        display: [fresh(), fresh()],
        issued: 0,
    }
}

// Paired redraw cases in tests/drivers/scanout_host_test.cpp at 3a0fe65a.
#[test]
fn display_redraws() {
    use super::{Displays, Matrix, TintWait, wait_for_tint};
    use core::cell::{Cell, RefCell};

    let shade = |blue| {
        let mut matrix = Matrix::IDENTITY;
        matrix.m[8] = blue;
        matrix
    };
    // Only Night Shift changes. The filter is identity, contrast and inversion are off.
    let set_matrix =
        |pair: &mut Displays, i, matrix: &Matrix, now| pair.give_matrix(i, 0, matrix, 0, now);
    let any = [u32::MAX; 2];
    let on = |_| true;
    let idle = |_| (0, 0);
    let swaps = EMPTY_SWAPS;
    let next = |pair: &Displays, now| pair.next(&swaps, &any, now, on, idle);

    let mut pair = displays();
    assert!(!set_matrix(&mut pair, 0, &Matrix::IDENTITY, 0));
    assert_eq!(next(&pair, 1_000_000), (2, false));
    pair.display[0].show(7, 0, 0);
    assert!(set_matrix(&mut pair, 0, &shade(10), 1000));
    assert!(!set_matrix(&mut pair, 0, &shade(10), 2000));
    // Give macOS time to draw with the new matrix.
    assert_eq!(next(&pair, 10_999), (2, true));
    assert_eq!(next(&pair, 11_000).0, 0);
    pair.display[0].show(8, pair.display[0].id, 5000);
    assert_eq!(next(&pair, 1_000_000), (2, false));

    // A slow driver gets only the newest matrix. A change during drawing needs another redraw.
    for step in 20..30 {
        assert!(set_matrix(&mut pair, 0, &shade(step), 1_000_000));
    }
    assert_eq!(next(&pair, 2_000_000).0, 0);
    let drawn = pair.display[0].id;
    assert!(set_matrix(&mut pair, 0, &shade(30), 2_000_000));
    pair.display[0].show(8, drawn, 2_000_100);
    assert_eq!(next(&pair, 2_100_000).0, 0);
    pair.display[0].show(8, pair.display[0].id, 2_100_100);
    assert_eq!(next(&pair, 3_000_000).0, 2);

    // A failed redraw applies only to this change, even if the next one restores the identity.
    assert!(set_matrix(&mut pair, 0, &Matrix::IDENTITY, 3_000_000));
    assert_eq!(pair.display[0].id, 0);
    assert_eq!(next(&pair, 4_000_000).0, 0);
    let gave_up = [pair.display[0].change, u32::MAX];
    assert_eq!(pair.next(&swaps, &gave_up, 4_000_000, on, idle), (2, false));
    set_matrix(&mut pair, 0, &shade(2), 4_000_000);
    pair.display[0].show(8, pair.display[0].id, 4_000_000);
    set_matrix(&mut pair, 0, &Matrix::IDENTITY, 4_000_000);
    assert_eq!(pair.next(&swaps, &gave_up, 4_100_000, on, idle).0, 0);

    // Mirrored displays share the matrix identifier until one changes.
    let mut pair = displays();
    pair.display[0].show(1, 0, 0);
    pair.display[1].show(2, 0, 0);
    set_matrix(&mut pair, 0, &shade(5), 0);
    set_matrix(&mut pair, 1, &shade(5), 0);
    assert_ne!(pair.display[0].id, 0);
    assert_eq!(pair.display[0].id, pair.display[1].id);
    set_matrix(&mut pair, 1, &shade(6), 0);
    assert_ne!(pair.display[0].id, pair.display[1].id);
    let busy = |i| (u32::from(i == 0), 0);
    assert_eq!(pair.next(&swaps, &any, 100_000, on, busy), (1, true));
    assert_eq!(
        pair.next(&swaps, &any, 100_000, |i| i == 1, idle),
        (1, false)
    );
    pair.display[1].show(2, pair.display[1].id, 100_000);
    assert_eq!(next(&pair, 100_000).0, 0);
    assert_eq!(
        pair.next(&swaps, &any, 100_000, |_| false, idle),
        (2, false)
    );

    // During sleep macOS may change the matrix, start drawing or close the client.
    let pair = RefCell::new(displays());
    pair.borrow_mut().display[0].show(3, 0, 0);
    let now = Cell::new(1000);
    let owner = Cell::new(true);
    let drawing = Cell::new(false);
    let mut which = 0;
    let mut sleeps = 0;
    let owned = || owner.get();
    let poll = || {
        pair.borrow().next(&swaps, &any, now.get(), on, |_| {
            (u32::from(drawing.get()), 0)
        })
    };
    let result = wait_for_tint(&mut which, owned, poll, |timer| {
        now.set(now.get() + 4000);
        sleeps += 1;
        if sleeps == 1 {
            assert!(!timer);
            set_matrix(&mut pair.borrow_mut(), 0, &shade(1), now.get());
            drawing.set(true);
        } else {
            assert!(timer);
        }
        if sleeps == 6 {
            drawing.set(false);
        }
        true
    });
    assert_eq!(result, TintWait::Found);
    assert_eq!(which, 0);
    assert_eq!(sleeps, 6);
    let id = pair.borrow().display[0].id;
    pair.borrow_mut().display[0].show(3, id, now.get());
    let result = wait_for_tint(&mut which, owned, poll, |timer| {
        assert!(!timer);
        owner.set(false);
        true
    });
    assert_eq!(result, TintWait::Closed);
    owner.set(true);
    assert_eq!(
        wait_for_tint(&mut which, owned, poll, |_| false),
        TintWait::Interrupted
    );
}

#[test]
fn display_tint() {
    use super::{Colors, Matrix};

    let shade = |blue| {
        let mut colors = Colors::DEFAULT;
        colors.matrix.m[8] = blue;
        colors
    };
    let mut pair = displays();
    let any = u32::MAX;
    assert!(!pair.set(0, &Colors::DEFAULT, 0));
    assert_eq!(pair.display[0].candidate(any, 1_000_000), 0);
    pair.display[0].show(7, 0, 0);
    assert!(pair.set(0, &shade(10), 1000));
    assert!(!pair.set(0, &shade(10), 2000));
    assert_eq!(pair.display[0].candidate(any, 10_999), 1);
    assert_eq!(pair.display[0].candidate(any, 11_000), 2);
    pair.display[0].show(8, pair.display[0].id, 5000);
    assert_eq!(pair.display[0].candidate(any, 1_000_000), 0);

    // A drawing started with the previous matrix must be refreshed again.
    for step in 20..30 {
        assert!(pair.set(0, &shade(step), 1_000_000));
    }
    assert_eq!(pair.display[0].candidate(any, 2_000_000), 2);
    let drawn = pair.display[0].id;
    assert!(pair.set(0, &shade(30), 2_000_000));
    pair.display[0].show(8, drawn, 2_000_100);
    assert_eq!(pair.display[0].candidate(any, 2_100_000), 2);
    pair.display[0].show(8, pair.display[0].id, 2_100_100);
    assert_eq!(pair.display[0].candidate(any, 3_000_000), 0);
    assert!(pair.set(0, &Colors::DEFAULT, 3_000_000));
    assert_eq!(pair.display[0].id, 0);
    assert_eq!(pair.display[0].candidate(any, 4_000_000), 2);
    let gave_up = pair.display[0].change;
    assert_eq!(pair.display[0].candidate(gave_up, 4_000_000), 0);
    pair.set(0, &shade(2), 4_000_000);
    pair.display[0].show(8, pair.display[0].id, 4_000_000);
    pair.set(0, &Colors::DEFAULT, 4_000_000);
    assert_eq!(pair.display[0].candidate(gave_up, 4_100_000), 2);
    pair.display[0].show(8, 0, 4_000_000);
    assert!(!pair.display[0].stale());
    pair.set(0, &shade(1), 5_000_000);
    pair.display[0].show(0, 0, 5_000_000);
    assert!(!pair.display[0].stale());
    pair.display[0].show(9, 0, 5_000_000);
    assert!(pair.display[0].stale());
    pair.drawn(9);
    assert!(!pair.display[0].stale());

    // Mirrored displays share an identifier only while their matrices agree.
    let mut pair = displays();
    pair.display[0].show(1, 0, 0);
    pair.display[1].show(2, 0, 0);
    pair.set(0, &shade(5), 0);
    pair.set(1, &shade(5), 0);
    assert_ne!(pair.display[0].id, 0);
    assert_eq!(pair.display[0].id, pair.display[1].id);
    pair.set(1, &shade(6), 0);
    assert_ne!(pair.display[0].id, pair.display[1].id);

    // Removing both the color filter and Night Shift restores the picture on screen.
    let mut pair = displays();
    pair.display[0].show(4, 0, 0);
    let filter = shade(Matrix::ONE / 2).matrix;
    let night = shade(Matrix::ONE / 4).matrix;
    assert!(pair.give_matrix(0, 1, &filter, 70, 0));
    assert!(pair.display[0].stale());
    assert!(pair.give_matrix(0, 0, &night, 70, 0));
    assert!(pair.display[0].colors.same(&shade(Matrix::ONE / 8)));
    assert!(pair.display[1].colors.same(&Colors::DEFAULT));
    assert!(!pair.give_matrix(0, 1, &filter, 70, 0));
    assert!(pair.give_matrix(0, 1, &Matrix::IDENTITY, 70, 0));
    assert!(pair.display[0].colors.same(&shade(Matrix::ONE / 4)));
    assert!(pair.give_matrix(0, 0, &Matrix::IDENTITY, 70, 0));
    assert_eq!(pair.display[0].id, 0);
    assert!(!pair.display[0].stale());

    // Changes belong to the client that supplied them.
    pair.give_matrix(0, 1, &shade(1).matrix, 70, 0);
    pair.give_matrix(0, 0, &shade(2).matrix, 70, 0);
    pair.give_matrix(1, 1, &shade(3).matrix, 71, 0);
    assert!(!pair.leave(0, 71, 0));
    assert!(!pair.leave(0, 0, 0));
    assert_ne!(pair.display[0].id, 0);
    assert!(pair.leave(0, 70, 0));
    assert_eq!(pair.display[0].id, 0);
    assert_ne!(pair.display[1].id, 0);
    assert!(!pair.leave(0, 70, 0));
    assert!(pair.give_matrix(0, 1, &shade(5).matrix, 72, 0));
    assert!(pair.display[0].colors.same(&shade(5)));

    let mut pair = displays();
    pair.display[0].show(5, 0, 0);
    assert!(!pair.give_tone(0, 2, 0, 70, 0));
    assert!(!pair.give_tone(0, 3, 0, 70, 0));
    assert!(!pair.display[0].stale());
    assert!(pair.give_tone(0, 3, 1, 70, 0));
    assert!(pair.display[0].stale());
    assert_ne!(pair.display[0].id, 0);
    assert!(pair.give_tone(0, 2, 9, 70, 0));
    assert!(pair.give_matrix(0, 1, &shade(4).matrix, 70, 0));
    let colors = Colors {
        contrast: 9,
        inverted: true,
        ..shade(4)
    };
    assert!(pair.display[0].colors.same(&colors));
    assert!(!pair.display[0].colors.same(&Colors {
        inverted: false,
        ..colors
    }));
    assert_eq!(pair.display[0].colors.tone(), 9 | (1 << 31));
    assert!(pair.give_tone(0, 3, 0, 70, 0));
    assert!(pair.give_matrix(0, 1, &Matrix::IDENTITY, 70, 0));
    assert_ne!(pair.display[0].id, 0);
    assert!(pair.display[0].colors.same(&Colors {
        contrast: 9,
        ..Colors::DEFAULT
    }));
    assert!(pair.leave(0, 70, 0));
    assert_eq!(pair.display[0].id, 0);
    assert!(pair.display[0].colors.same(&Colors::DEFAULT));
}

#[test]
fn redraw_swaps() {
    use super::{Again, free};

    assert!(free(0, 0));
    for state in 1..=3 {
        assert!(!free(state, 0));
        assert!(!free(state, 999_999));
        assert!(free(state, 1_000_000));
    }
    let begin = |drawing| Again {
        drawing,
        swapped: 0,
    };
    let mut again = begin(true);
    assert!(again.drawing);
    assert!(again.waits(1, 0));
    assert!(again.waits(1, 500_000));
    assert!(!again.waits(1, 1_000_000));
    assert!(!again.waits(0, 0));
    again.swap(4, 3);
    again.swap(5, 3);
    assert_eq!(again.end(), 5);
    assert!(!again.drawing);
    assert_eq!(again.end(), 0);
    again = begin(true);
    again.swap(5, 3);
    again.swap(3, 3);
    assert_eq!(again.end(), 0);
    again = begin(false);
    assert!(!again.drawing);
    assert!(!again.waits(1, 0));
    assert_eq!(again.end(), 0);
}
