//! Independent workgroup and time-slice reference from mfcs.c at 0ba96e3.
use crate::compiler::{Dimensions, RunResult, Slice, WorkgroupBox, plan, run};
use core::array::from_fn;

fn choose_local(threads: Dimensions, flags: u32) -> Option<(Dimensions, bool)> {
    let total: u32 = threads.iter().product();
    if total <= 256 {
        return Some((threads, false));
    }
    if flags & 1 != 0 {
        let mut budget = 256;
        let mut local = [1; 3];
        for axis in 0..3 {
            for divisor in 1..=threads[axis].min(budget) {
                if threads[axis].is_multiple_of(divisor) {
                    local[axis] = divisor;
                }
            }
            budget /= local[axis];
        }
        return Some((local, false));
    }
    (flags & 2 != 0 && total <= 1024).then_some((threads, true))
}

fn compare_plan(flags: u32, groups: Dimensions, threads: Dimensions, grid: Option<Dimensions>) {
    let actual = plan(
        groups,
        threads,
        grid,
        flags & 1 != 0,
        flags & 2 != 0,
        flags & 4 != 0,
    );
    let choice = choose_local(threads, flags);
    assert_eq!(choice.is_some(), actual.whole[0] != 0);
    let Some((whole, coarsened)) = choice else {
        return;
    };
    assert_eq!(actual.whole, whole);
    let wg = from_fn(|i| groups[i] * if coarsened { 1 } else { threads[i] / whole[i] });
    assert_eq!(actual.groups, wg);
    let extent = grid.unwrap_or_else(|| from_fn(|i| groups[i] * threads[i]));
    assert_eq!(actual.grid, extent);
    let mut boxes = Vec::new();
    if grid.is_none()
        || !(flags & 4 != 0 || coarsened)
        || (0..3).all(|i| extent[i].is_multiple_of(whole[i]))
    {
        boxes.push(([0; 3], wg, whole, coarsened, grid.is_some()));
    } else {
        // A barrier or a coarsened group needs separate variants for
        // partial groups, with the edge chosen by one bit per axis.
        for partial in 0..8 {
            let mut first = [0; 3];
            let mut count = [0; 3];
            let mut local = whole;
            let mut empty = false;
            for i in 0..3 {
                let last = partial & (1 << i) != 0;
                if last {
                    first[i] = extent[i] / whole[i];
                    count[i] = 1;
                    local[i] = extent[i] % whole[i];
                } else {
                    count[i] = extent[i] / whole[i];
                }
                empty |= count[i] == 0 || local[i] == 0;
            }
            if !empty {
                assert!(boxes.len() < 8);
                boxes.push((
                    first,
                    count,
                    local,
                    local.iter().product::<u32>() > 256,
                    false,
                ));
            }
        }
    }
    assert_eq!(actual.count as usize, boxes.len());
    for (b, (first, count, local, coarsened, bounded)) in actual.boxes.iter().zip(boxes) {
        assert_eq!(b.first, first);
        assert_eq!(b.groups, count);
        assert_eq!(b.local, local);
        assert_eq!(b.coarsened, u32::from(coarsened));
        assert_eq!(b.bounded, u32::from(bounded));
    }
}

pub(super) fn boxes() {
    let mut plans = 0;
    let sizes = [
        [1, 1, 1],
        [4, 4, 4],
        [16, 8, 2],
        [32, 16, 1],
        [32, 32, 1],
        [257, 1, 1],
        [1024, 1, 1],
        [1025, 1, 1],
        [33, 9, 5],
        [5, 13, 3],
        [8, 8, 16],
    ];
    for flags in 0..8 {
        for threads in sizes {
            for mask in 0..8 {
                let groups = from_fn(|i| {
                    if mask & (1 << i) != 0 {
                        1
                    } else {
                        [5, 7, 3][i]
                    }
                });
                compare_plan(flags, groups, threads, None);
                plans += 1;
                for partial in 0..8 {
                    let grid = from_fn(|i| {
                        groups[i] * threads[i] - ((partial >> i) & 1) * (threads[i] / 2)
                    });
                    compare_plan(flags, groups, threads, Some(grid));
                    plans += 1;
                }
            }
        }
    }
    println!("PASS {plans} dispatch plans");
}

fn elapsed(index: usize) -> u64 {
    [0, 80, 81, 82, 187, 93, 212, 719][index % 8]
}

fn reference(
    [nx, ny, nz]: Dimensions,
    uneven: bool,
    estimate: f32,
    peak: f32,
    fail_at: usize,
) -> (RunResult, Vec<Slice>) {
    let mut trace = Vec::new();
    let mut result = RunResult {
        us_per_wg: estimate,
        peak_us: peak,
        ..RunResult::default()
    };
    let all = u64::from(nx) * u64::from(ny) * u64::from(nz);
    let mut done = 0u64;
    let mut last = 0;
    let mut top = 0.0f32;
    while done < all {
        let mut want = if result.us_per_wg > 0.0 {
            (20000.0 / result.us_per_wg) as u64
        } else if all <= 4 {
            all
        } else {
            all.div_ceil(64)
        };
        if last != 0 && want > last * 8 {
            want = last * 8;
        }
        if uneven && all * 16 * 4 * 4 >= 256 * 1024 {
            let most = if last != 0 {
                all.div_ceil(8)
            } else {
                all.div_ceil(64)
            };
            want = want.min(most);
        }
        if uneven && result.peak_us > 0.0 {
            want = want.min((200000.0 / result.peak_us) as u64);
        }
        want = want.clamp(1, 1 << 22);

        let x = (done % u64::from(nx)) as u32;
        let y = (done / u64::from(nx) % u64::from(ny)) as u32;
        let z = (done / u64::from(nx) / u64::from(ny)) as u32;
        let mut groups = [nx - x, 1, 1];
        if x != 0 || want < u64::from(nx) || nx > 65535 {
            groups[0] = groups[0].min(want as u32).min(65535);
        } else if y != 0 || want < u64::from(nx) * u64::from(ny) || ny > 65535 {
            groups[1] = (want / u64::from(nx)).min(u64::from(ny - y)).min(65535) as u32;
        } else {
            let layers = want / u64::from(nx) / u64::from(ny);
            groups[1] = ny;
            groups[2] = layers.min(u64::from(nz - z)).min(65535) as u32;
        }
        let n = groups.into_iter().map(u64::from).product::<u64>();
        result.slices += 1;
        assert!(trace.len() < 4096);
        trace.push(Slice {
            base: [2 + x, 11 + y, 7 + z],
            groups,
            not_first: u32::from(done != 0),
            not_last: u32::from(done + n < all),
        });
        if trace.len() == fail_at {
            result.us_per_wg = if result.us_per_wg > 0.0 {
                result.us_per_wg * 8.0
            } else {
                20000.0
            };
            return (result, trace);
        }
        let time = elapsed(trace.len() - 1);
        let per = (if time > 81 { time - 80 } else { 1 }) as f32 / n as f32;
        if per > result.us_per_wg {
            result.us_per_wg = per;
        }
        if per > top {
            top = per;
        }
        if per > result.peak_us {
            result.peak_us = per;
        }
        result.us += time;
        done += n;
        last = n;
    }
    if top < result.us_per_wg {
        // Clang contracts the original update on ARM64 and rounds twice on Intel.
        let delta = top - result.us_per_wg;
        result.us_per_wg = if cfg!(target_arch = "aarch64") {
            0.1f32.mul_add(delta, result.us_per_wg)
        } else {
            result.us_per_wg + delta * 0.1
        };
    }
    result.ok = 1;
    (result, trace)
}

pub(super) fn submissions() {
    let mut runs = 0;
    let mut submitted = 0;
    let mut compare = |groups, uneven, estimate, peak, fail_at| {
        let (expected, trace) = reference(groups, uneven, estimate, peak, fail_at);
        let region = WorkgroupBox {
            groups,
            first: [2, 11, 7],
            ..WorkgroupBox::default()
        };
        let mut index = 0;
        let actual = run(region, [16, 4, 4], uneven, estimate, peak, |slice| {
            let saved = trace[index];
            assert_eq!(slice.base, saved.base);
            assert_eq!(slice.groups, saved.groups);
            assert_eq!(slice.not_first, saved.not_first);
            assert_eq!(slice.not_last, saved.not_last);
            let time = elapsed(index);
            index += 1;
            (index != fail_at).then_some(time)
        });
        assert_eq!(actual.slices as usize, index);
        assert_eq!(actual.slices, expected.slices);
        assert_eq!(actual.ok, expected.ok);
        assert_eq!(actual.us, expected.us);
        assert_eq!(actual.us_per_wg, expected.us_per_wg);
        assert_eq!(actual.peak_us, expected.peak_us);
        runs += 1;
        submitted += index;
    };
    let shapes = [
        [1, 1, 1],
        [4, 1, 1],
        [5, 1, 1],
        [13, 7, 3],
        [31, 33, 1],
        [16, 16, 4],
        [41, 5, 5],
    ];
    let costs = [
        (0.0, 0.0),
        (0.25, 0.25),
        (13.1, 512.0),
        (312.7, 200001.0),
        (30000.0, 40000.0),
    ];
    for shape in shapes {
        for (estimate, peak) in costs {
            for uneven in [false, true] {
                for fail in 0..4 {
                    compare(shape, uneven, estimate, peak, fail);
                }
            }
        }
    }
    for shape in [[65536, 2, 1], [1, 65536, 2], [1, 1, 65536], [4096, 1024, 3]] {
        compare(shape, false, 0.001, 0.0, 0);
    }
    println!("PASS {runs} runs, {submitted} slices");
}
