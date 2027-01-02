//! WindowServer pass ordering from tests/graphics/schedule_parity.c at d3a24cc5.
use super::{HeldClear, Target, clear_pass, flush, status};

#[test]
fn target_switches() {
    for flags in 0..128 {
        let parked = flags & 1 != 0;
        let active = flags & 2 != 0;
        let passes = flags & 4 != 0;
        let before = flags & 8 != 0;
        let same_parked = parked && !before && flags & 16 != 0;
        let same_open = active && !before && flags & 32 != 0;
        let can_park = !parked && active && flags & 64 != 0;
        let plan = Target {
            parked,
            active,
            passes,
            before,
            same_parked,
            same_open,
        }
        .switch();
        let saved = plan.try_park && can_park;
        let submitted = plan.submit && (!saved || before);

        // Operations observed by the caller: restore, park and submit.
        // Submitting before independent work still submits after a successful park.
        let expected = if before {
            (parked && !passes, can_park, true)
        } else if same_parked {
            (true, false, false)
        } else if parked && !passes {
            (true, false, true)
        } else if active && !same_open {
            (false, can_park, !can_park)
        } else {
            (false, false, false)
        };
        assert_eq!((plan.restore, saved, submitted), expected, "flags={flags}");
    }
    for flags in 0..8 {
        let mut active = flags & 1 != 0;
        let draws = flags & 2 != 0;
        let same = flags & 4 != 0;
        let plan = clear_pass(active, u32::from(draws), same);
        assert_eq!(plan.submit, active && draws);
        if active && draws {
            active = false;
        }
        assert_eq!(plan.begin, !active);
        assert_eq!(plan.replace, active && same && !draws);
    }
}

#[test]
fn held_clears_and_selective_flushes() {
    let colors = [
        [0.0; 4],
        [-0.0, 0.0, -0.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
        [0.0, f32::NAN, 0.0, 0.0],
    ];
    for flags in 0..64 {
        let active = flags & 1 != 0;
        let load = flags & 2 != 0;
        let dead = flags & 4 != 0;
        let dst = if flags & 8 != 0 { 17 } else { 19 };
        let same = dst == 17 && flags & 16 != 0;
        let generation = if flags & 32 != 0 { u64::MAX } else { 0 };
        let held = |color| HeldClear {
            active,
            handle: 17,
            generation,
            color,
        };

        let mut clear = held(colors[0]);
        let pass = clear.begin(dst, 256, same, load);
        let consumed = active && same;
        assert_eq!(pass.submit, active && !same && dst == 17);
        assert_eq!(pass.fold, consumed && load);
        assert_eq!(
            pass.generation,
            if consumed && generation != 0 {
                u64::MAX
            } else {
                256
            }
        );
        assert_eq!(clear.active, active && !consumed);

        for (c, color) in colors.into_iter().enumerate() {
            for o in 0..=colors.len() {
                let mut clear = held(color);
                // Only the first two colors are transparent black. Signed
                // zeros compare equal, but no component may be rewritten.
                let expected = match (dead, active && same && c < 2, o < 2) {
                    (true, _, _) => 0,
                    (false, true, _) => 1,
                    (false, false, true) => 2,
                    _ => 0,
                };
                assert_eq!(clear.take(dead, same, colors.get(o)) as u32, expected);
                assert_eq!(clear.active, active && expected != 1);
                assert_eq!(clear.color.map(f32::to_bits), color.map(f32::to_bits));
            }
        }

        // A selective flush can read more than the two inputs of a draw.
        // The final position in each sequence represents a miss.
        let clear = held(colors[0]);
        let mut reads = [0; 65];
        for n in 0..=reads.len() {
            let list = &mut reads[..n];
            for at in 0..=n {
                if at < n {
                    list[at] = 17;
                }
                let conflict = dst == 17 && !same;
                assert_eq!(
                    clear.needed(dst, same, list),
                    active && (conflict || at < n)
                );
                assert_eq!(clear.needed(0, true, list), active && at < n);
                if at < n {
                    list[at] = 0;
                }
            }
        }
    }
}

#[test]
fn flush_modes_and_pending_slots() {
    // Restore, force, wait for queue, drain, held-clear replay, submit all and submit open.
    let sync = [
        [false, false, false],
        [true, true, true],
        [false, true, false],
        [true, true, true],
        [true, true, true],
    ];
    let asynchronous = [
        [false, false, false],
        [true, true, true],
        [false, true, false],
        [true, true, false],
        [false, true, false],
    ];
    for (async_backend, table) in [(false, sync), (true, asynchronous)] {
        for (request, expected) in table.into_iter().enumerate() {
            let plan = flush(request as u32, async_backend);
            assert_eq!([plan.restore, plan.force, plan.wait], expected);
        }
    }

    for bits in 0..16 {
        let active = bits & 1 != 0;
        let parked = bits & 2 != 0;
        let held = bits & 4 != 0;
        let dead = bits & 8 != 0;
        for k in 0..=24 {
            let mut slots = [false; 24];
            if k < 24 {
                slots[k] = true;
            }
            let result = status(&slots, active, parked, held, dead);
            assert_eq!(result.work, active || k < 24);
            assert_eq!(result.fused, !dead && bits & 3 != 0);
            assert_eq!(result.pending, !dead && (bits & 7 != 0 || k < 24));
            assert_eq!(result.nowait, bits & 13 == 1);
        }
    }
}
