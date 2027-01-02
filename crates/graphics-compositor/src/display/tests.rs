//! Display pairing, presentation and stream admission from display_parity.c at df9f083f.
use super::{Displays, Source, Target, attach_scanout};
use crate::batch::SurfaceRef;
use crate::display::{Output, Presentation, conversion};
use crate::draw_plan::{Progress, Room};
use crate::rings::Usage;
use crate::storage::{Selected, StreamBuffers};
use core::ptr::NonNull;

fn source() -> Source {
    Source {
        reference: SurfaceRef {
            handle: 17,
            surface_id: 0,
        },
        va: 4096,
        width: 640,
        height: 480,
        pitch: 5120,
        len: 4096 * 1024,
        bpp: 8,
        fmt: 5,
        ..Source::default()
    }
}

fn target(source: &Source) -> Target {
    // SAFETY: The fixture initializes all descriptor fields, including both plane layouts.
    unsafe { Source::target(source) }
}

#[test]
fn pairing() {
    let mut next = u32::MAX - 8;
    let mut table = Displays::starting_at(next);
    let mut history = std::vec::Vec::new();
    let mut epochs = [None::<u32>; 12];
    for i in 0..64_u32 {
        let mut src = source();
        src.reference.handle += i / 4;
        src.va += (i % 4) / 2 * 1024;
        src.offset = i * 4;
        src.fmt = if i & 1 != 0 { 5 } else { 0 };
        let dst = Source {
            reference: SurfaceRef {
                handle: 42 + i % 5,
                surface_id: 0,
            },
            va: 65536 + i * 16,
            offset: i * 4,
            width: 640,
            height: 480,
            pitch: 2560,
            len: if i % 7 == 0 { 16 } else { 2048 * 1024 },
            bpp: 4,
            fmt: 0,
            clean: (i & 1) as u8,
            no_post_sync: (i & 2) as u8,
            ..Source::default()
        };
        // Adjacent pairs share the same BO and VA. Every seventh scanout
        // is too short, so it leaves both the previous pair and cursor intact.
        if i % 7 != 0 {
            let index = epochs
                .iter()
                .position(|entry| entry.is_some_and(|j| j / 2 == i / 2))
                .unwrap_or_else(|| {
                    let index = next as usize % 12;
                    next = next.wrapping_add(1);
                    index
                });
            epochs[index] = Some(i);
        }
        // SAFETY: Both descriptors are initialized. The table owns copies
        // of the selected fields and this fixture never releases a BO.
        unsafe { attach_scanout(&mut table, &src, &dst) };
        assert_eq!(table.cursor(), next);
        if i % 9 == 8 {
            table.forget(dst.reference.handle);
            for entry in &mut epochs {
                if entry.is_some_and(|j| j % 5 == i % 5) {
                    *entry = None;
                }
            }
        }
        history.push(target(&src));
        for (j, key) in history.iter().enumerate() {
            let j = j as u32;
            let found = table.find(key);
            assert_eq!(found.is_some(), epochs.contains(&Some(j)));
            if let Some(scanout) = found {
                let client = &scanout.client;
                assert_eq!((client.handle, client.va), (42 + j % 5, 65536 + j * 16));
                assert_eq!((client.size, scanout.offset), (2048 * 1024, j * 4));
                assert_eq!(
                    (client.clean, client.no_post_sync),
                    (j & 1 != 0, j & 2 != 0)
                );
                assert_eq!((client.surface_id, client.generation), (0, 0));
                assert_eq!(
                    (scanout.width, scanout.height, scanout.pitch),
                    (640, 480, 2560)
                );
            }
        }
    }
}

#[test]
fn presentation() {
    for fmt in 0..=5 {
        for flags in 0..64 {
            let mut src = source();
            src.fmt = fmt;
            if flags & 1 != 0 {
                src.reference.handle = 0;
            }
            let output = Output {
                handle: 42 + u32::from(flags & 2 != 0),
                draws: flags & 4,
                second: flags & 8 != 0,
                stored: flags & 16 != 0,
                copy: flags & 32 != 0,
            };
            assert_eq!(output.uses(42), flags & (8 | 32) != 0 && flags & 2 == 0);
            for change in 0..=10 {
                let mut dst = src.clone();
                match change {
                    1 => dst.reference.handle += 1,
                    2 => dst.va += 1,
                    3 => dst.offset += 1,
                    4 => dst.width += 1,
                    5 => dst.height += 1,
                    6 => dst.pitch += 1,
                    7 => dst.fmt += 1,
                    8 => dst.alpha_offset += 1,
                    9 => dst.alpha_pitch += 1,
                    10 => {
                        dst.generation += 1;
                        dst.len += 1;
                        dst.reference.surface_id += 1;
                        dst.clean += 1;
                        dst.bpp += 1;
                    }
                    _ => {}
                }
                let same = matches!(change, 0 | 10);
                assert_eq!(target(&dst) == target(&src), same);
                for n in [-1, 0, 1, 2, 96, 97] {
                    let expected = if !same || !(1..=96).contains(&n) {
                        Presentation::REJECT
                    } else if fmt == 0 && flags & (1 | 4) == 4 {
                        Presentation::COPY
                    } else if fmt != 0 && flags & (2 | 8 | 16) == 8 {
                        Presentation::CONVERT
                    } else {
                        Presentation::REJECT
                    };
                    assert!(output.present(&target(&dst), &target(&src), 42, n) == expected);
                }
            }
        }
    }
    for (mode, draws, bytes) in [
        (Presentation::COPY, 7, (120, 2048)),
        (Presentation::CONVERT, 8, (360, 3072)),
        (Presentation::STANDALONE, 1, (120, 2048)),
    ] {
        let mut progress = Progress::with_usage(120, 2048, 7, 3);
        mode.record(&mut progress);
        assert_eq!(progress.ops, 3 | 1 << 31);
        assert_eq!(progress.draws, draws);
        assert_eq!(progress.stream_bytes(), bytes);
    }
}

#[test]
fn conversion_streams() {
    let mut objects = [0_u8; 4];
    let buffers = objects.each_mut().map(|p| Some(NonNull::from(p).cast()));
    for flags in 0..32_u32 {
        let bos: [_; 64] = core::array::from_fn(|i| {
            if i < 3 && flags & (1 << i) != 0 {
                buffers[i]
            } else {
                buffers[3]
            }
        });
        for count in 56..=64 {
            for v in [
                0,
                2048 - 240,
                2048 - 239,
                (512 << 10) - 240,
                (512 << 10) - 239,
            ] {
                for p in [0, 3072, 3073, (148 << 10) - 1024, (148 << 10) - 1023] {
                    let usage = Usage::new((v, p), 1 << 20, 10 << 20);
                    let mut room = Room::with_usage(usage);
                    room.streams = StreamBuffers {
                        compact: buffers[0],
                        vertex: buffers[1],
                        params: buffers[2],
                    };
                    room.active = flags & 8 != 0;
                    room.commands_fit = flags & 16 != 0;
                    room.count = count;
                    room.foreign = 40;
                    let vertex = usize::from(v > 2048 - 240);
                    let params = 2 * usize::from(p > 3072);
                    let check = |selected: Selected| {
                        assert_eq!(selected.vertex, buffers[vertex]);
                        assert_eq!(selected.params, buffers[params]);
                        assert_eq!(
                            selected.param_offset,
                            p + if params == 0 { 2048 } else { 0 }
                        );
                    };
                    check(room.streams.select(usage, 240, 1024));
                    // Five non-stream BOs, plus each distinct selected stream
                    // missing from the first three entries of the job.
                    let required = (1_u32 << vertex) | (1 << params);
                    let fits = flags & 24 == 24
                        && v + 240 <= 512 << 10
                        && p + 1024 <= 148 << 10
                        && count + 5 + (required & !flags).count_ones() <= 64;
                    let job = if room.active {
                        &bos[..count as usize]
                    } else {
                        &[]
                    };
                    let plan = conversion(&room, job);
                    assert_eq!(plan.key, if fits { 1 << 60 } else { 0 });
                    if fits {
                        check(plan.streams);
                    }
                }
            }
        }
    }
}
