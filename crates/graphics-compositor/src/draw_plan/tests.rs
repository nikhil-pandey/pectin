//! Input preparation, ring admission and blur reach from draw_plan_parity.c at df9f083f.
use super::{
    Action, Inputs, Plan, Progress, Reservation, Room, StreamBuffers, Surface, Usage, blur_reach,
};
use crate::compositor::{Image, tests::expected_layout};
use core::ptr::NonNull;

impl Progress {
    pub(crate) fn with_usage(vertex_bytes: u32, param_bytes: u32, draws: u32, ops: u32) -> Self {
        Self {
            vertex_bytes,
            param_bytes,
            draws,
            ops,
        }
    }
}

impl Room {
    #[cfg(native_compositor_unit)]
    pub(crate) fn binding(
        active: bool,
        cache_used: bool,
        copy: bool,
        streams: StreamBuffers,
    ) -> Self {
        Self {
            active,
            cache_used,
            copy,
            streams,
            commands_fit: true,
            ..Self::default()
        }
    }

    pub(crate) fn with_usage(usage: Usage) -> Self {
        Self {
            usage,
            ..Self::default()
        }
    }
}

impl Plan {
    #[cfg(native_compositor_unit)]
    pub(crate) fn binding() -> Self {
        Self {
            picture_key: 0,
            pipeline_key: 0,
            vertex_bytes: 240,
            param_bytes: 1024,
            tiled: false,
            opaque: false,
        }
    }

    pub(crate) fn picture_key(&self) -> u64 {
        self.picture_key
    }
}

fn texture(width: u32) -> Surface {
    Surface {
        width,
        height: 1,
        pitch: width,
        len: width,
        fmt: 2,
        ..Surface::default()
    }
}

fn input_pair(widths: [u32; 2], hits: u32) {
    let mut inputs = Inputs::default();
    let (mut small, mut large, mut total) = (0, 0, 0);
    let mut cached = None;
    for (slot, width) in widths.into_iter().enumerate() {
        let source = Surface {
            cpu: 1,
            ..texture(width)
        };
        let result = inputs.prepare(slot as u32, source, 1, 7);
        let image = Image {
            width,
            height: 1,
            fmt: 2,
            ..Image::default()
        };
        let Some(layout) = expected_layout(image) else {
            assert_eq!(result, Err(c"tex-too-big"));
            return;
        };
        let bytes = layout.size as u32;
        let needs_cache = bytes > 10 << 20;
        if needs_cache && cached.is_some() {
            assert_eq!(result, Err(c"two-big-tex"));
            return;
        }
        assert_eq!(result, Ok(()));
        let stage = &inputs.stages[slot];
        assert_eq!(stage.kind, if needs_cache { 2 } else { 1 });
        assert_eq!((stage.bytes, stage.pitch), (bytes, layout.pitch));
        assert_eq!((stage.alpha_offset, stage.alpha_pitch), (0, 0));
        let hit = hits & (1 << slot) != 0;
        inputs.hits[slot] = hit;
        if needs_cache {
            cached = Some(hit);
        } else {
            total += bytes;
            if !hit {
                if bytes > 256 << 10 {
                    large += bytes;
                } else {
                    small += bytes;
                }
            }
        }
    }
    assert_eq!(inputs.reserve(), small <= 1 << 20 && large <= 10 << 20);
    assert_eq!(inputs.big_miss, cached == Some(false));
    assert_eq!(inputs.reservation.amounts(), (small, large, total));
}

#[test]
fn inputs() {
    let widths = [
        16,
        256 << 10,
        (256 << 10) + 1,
        10 << 20,
        (10 << 20) + 1,
        64 << 20,
        (64 << 20) + 1,
    ];
    for first in widths {
        for second in widths {
            for hits in 0..4 {
                input_pair([first, second], hits);
            }
        }
    }
    let mut inputs = Inputs::default();
    assert_eq!(inputs.prepare(1, texture(8), 1, 7), Err(c"tex-cpu-bounds"));
    let gpu = || Surface {
        va: 4096,
        handle: 7,
        ..texture(8)
    };
    assert_eq!(inputs.prepare(1, gpu(), 1, 7), Err(c"tex-alias-dst"));
    assert_eq!(inputs.prepare(1, gpu(), 1, 8), Ok(()));
    assert!(inputs.reserve());
    assert_eq!(inputs.reservation.amounts().2, 0);
    assert!(!inputs.big_miss);
}

#[test]
fn actions() {
    let mut objects = [0_u8; 4];
    let buffers = objects.each_mut().map(|p| Some(NonNull::from(p).cast()));
    let plan = Plan {
        picture_key: 0,
        pipeline_key: 0,
        vertex_bytes: 240,
        param_bytes: 2048,
        tiled: false,
        opaque: false,
    };
    for flags in 0..256 {
        let mut readers = [false; 24];
        readers[23] = flags & 1 != 0;
        let inputs = Inputs {
            big_miss: flags & 2 != 0,
            reservation: Reservation::default().add(16, false),
            ..Inputs::default()
        };
        let bos: [_; 64] =
            core::array::from_fn(|i| buffers[if flags & 4 != 0 { i % 3 } else { 3 }]);
        for count in 56..=64 {
            for limit in 0..5 {
                let room = Room {
                    streams: StreamBuffers {
                        compact: buffers[0],
                        vertex: buffers[1],
                        params: buffers[2],
                    },
                    active: flags & 8 != 0,
                    cache_used: flags & 16 != 0,
                    second_store: flags & 32 != 0,
                    copy: flags & 64 != 0,
                    commands_fit: flags & 128 != 0,
                    count,
                    usage: Usage {
                        vertex: (512 << 10) - 240 + u32::from(limit == 1),
                        params: (148 << 10) - 2048 + u32::from(limit == 2),
                        small: (1 << 20) - 16 + u32::from(limit == 3),
                        large: 0,
                    },
                    foreign: 38 + u32::from(limit == 4),
                };
                // A miss with any live reader takes priority. Otherwise the active
                // job needs five more BO slots, plus two if both streams are new.
                let max_count = if flags & 4 != 0 { 59 } else { 57 };
                let expected = if flags & 2 != 0 && flags & (1 | 16) != 0 {
                    Action::Drain
                } else if flags & 8 != 0
                    && (flags & (32 | 64 | 128) != 128 || limit != 0 || count > max_count)
                {
                    Action::Queue
                } else {
                    Action::Continue
                };
                let job = if room.active {
                    &bos[..count as usize]
                } else {
                    &[]
                };
                assert_eq!(
                    plan.action(&inputs, &room, &readers, job) as u32,
                    expected as u32
                );
            }
        }
    }
}

#[test]
fn blur_prefixes() {
    let offsets = [
        [0., -0.125],
        [f32::NAN, 0.25],
        [0.75, 0.],
        [-0.25, 0.75],
        [0.95, -0.65],
        [1., 0.5],
        [0., -2.],
        [3., 0.],
    ];
    for (i, expected) in [42, 85, 416, 416, 527, 555, 678, 1665]
        .into_iter()
        .enumerate()
    {
        assert_eq!(blur_reach(&offsets[..=i], 555, 339), expected);
    }
}
