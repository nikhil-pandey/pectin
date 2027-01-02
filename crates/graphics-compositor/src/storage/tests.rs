//! Surface and upload storage from tests/graphics/storage_parity.c at 3af8a84c.
use super::{
    Binding, Buffer, Client, Foreign, Handle, Image, LargePool, Snapshot, Source, StreamBuffers,
    SyncHistory, Usage, drain_cache, find, raster, stage,
};
use crate::compositor::tests::expected_layout;
use core::ptr::NonNull;

#[test]
fn target_formats_and_wrappers() {
    // Native raster values in mfws.h order, checked against mfv3d.h in drawing.h.
    let formats = [0, 1, 0, 0, 2, 3, 0, 0, 2, 2, 0, 20, 0, 0, 0, 0, 2];
    for (fmt, expected) in formats.into_iter().enumerate() {
        let r = raster(fmt as i32, u32::MAX - 1, 19);
        assert_eq!(r.format, expected);
        assert_eq!(r.separate_alpha, fmt == 8);
        assert_eq!(r.alpha_offset, 17);
        assert_eq!(r.twin, fmt == 5);
    }
    for flags in 0..16 {
        let surface = Client {
            handle: flags & 1,
            va: 0x100000,
            size: 4096,
            clean: flags & 2 != 0,
            no_post_sync: flags & 4 != 0,
            ..Client::default()
        };
        let twin = flags & 8 != 0;
        let b = surface.target(twin);
        assert_eq!(
            (b.handle, b.offset, b.size),
            (surface.handle, surface.va, surface.size)
        );
        assert_eq!(b.no_sync, surface.clean);
        assert_eq!(b.no_post_sync, surface.no_post_sync);
        assert_eq!(b.client_mapped, twin || surface.handle != 0);
        assert!(b.map.is_none() && b.surface_id == 0);
        assert!(!b.shared_read && !b.binning && b.upload_bytes == 0);
        let name = if twin { c"ws_bgra" } else { c"ws_target" };
        assert_eq!(
            core::ffi::CStr::from_bytes_until_nul(&b.name).unwrap(),
            name
        );
    }
}

#[test]
fn foreign_buffers_and_sync_history() {
    let mut sources = Foreign {
        buffers: core::array::from_fn(|_| Buffer::default()),
        generations: [0; 40],
        count: 0,
    };
    for i in 0..256 {
        let key = i % 43;
        let handle = 1 + key / 2;
        let va = 4096 * (1 + key);
        let size = (i + 1) * 256;
        let generation = u64::from(key + if key % 2 == 1 { i } else { 0 });
        let index = sources.sample(Client {
            handle,
            va,
            size,
            surface_id: i + 200,
            generation,
            clean: i % 3 == 0,
            no_post_sync: false,
        });
        assert_eq!(sources.count, (i + 1).min(40));
        // The first 40 keys take slots in order. The three remaining keys
        // never fit. Revisiting a key grows its span but retains its first ID.
        assert_eq!(index, (key < 40).then_some(key));
        if key >= 40 {
            continue;
        }
        let b = &sources.buffers[key as usize];
        assert_eq!((b.handle, b.offset, b.size), (handle, va, size));
        assert_eq!(b.surface_id, key + 200);
        assert_eq!(b.no_sync, i == key && i % 3 == 0);
        assert!(b.no_post_sync && b.map.is_none() && b.client_mapped);
        assert_eq!(
            core::ffi::CStr::from_bytes_until_nul(&b.name).unwrap(),
            c"ws_tex"
        );
        let stable = i == key || key % 2 == 0;
        assert_eq!(
            sources.generations[key as usize],
            if stable { generation } else { 0 }
        );
    }
    let mut history = SyncHistory::empty();
    sources.record(&mut history, 3);
    // Only even keys have stable generations. Key 0 has generation zero,
    // and the destination's even key is 4. The remaining 18 keep their order.
    let mut expected = [(0, 0, 0); 64];
    for (index, key) in (2..40).step_by(2).filter(|&k| k != 4).enumerate() {
        expected[index] = (1 + key / 2, 4096 * (1 + key), u64::from(key));
    }
    history.check(&expected, 18);
}

fn handles(buffers: &mut [Buffer; 8]) -> [Handle; 8] {
    buffers.each_mut().map(|b| Some(NonNull::from(b).cast()))
}

#[test]
fn newest_snapshot_with_matching_planes() {
    let mut buffers = core::array::from_fn(|_| Buffer::default());
    let handles = handles(&mut buffers);
    let addresses = [0_u8; 64];
    let base = addresses.as_ptr().addr();
    for fmt in 0..=15 {
        let two = matches!(fmt, 8 | 14 | 15);
        let chroma = matches!(fmt, 14 | 15);
        let original = Source {
            image: Image {
                width: 33,
                height: 7,
                chroma_width: 17,
                chroma_height: 4,
                fmt,
            },
            pitch: 768,
            alpha_pitch: 128,
            cpu: base,
            alpha_cpu: base + 1,
        };
        // Project exactly the fields initialized by upload_source.
        let project = |mut source: Source| {
            if !matches!(source.image.fmt, 14 | 15) {
                source.image.chroma_width = 0;
                source.image.chroma_height = 0;
            }
            if !matches!(source.image.fmt, 8 | 14 | 15) {
                source.alpha_pitch = 0;
                source.alpha_cpu = 0;
            }
            source
        };
        let key = project(original);
        let mut table: [Snapshot; 32] = core::array::from_fn(|_| Snapshot::default());
        assert_eq!(find(&[], &key), None);
        let mut latest = None;
        for i in 0..32 {
            let mut source = original;
            let mut buffer = handles[i % 8];
            match i % 12 {
                1 => source.cpu = base + 2,
                2 => source.image.width += 1,
                3 => source.image.height += 1,
                4 => source.pitch += 1,
                5 => source.alpha_cpu = base + 3,
                6 => source.image.chroma_width += 1,
                7 => source.image.chroma_height += 1,
                8 => source.alpha_pitch += 1,
                9 => source.image.fmt = (fmt + 1) % 16,
                10 => buffer = None,
                _ => {}
            }
            table[i] = Snapshot {
                source: project(source),
                binding: Binding {
                    buffer,
                    ..Binding::default()
                },
            };
            let matched = match i % 12 {
                0 | 11 => true,
                5 | 8 => !two,
                6 | 7 => !chroma,
                _ => false,
            };
            if matched {
                latest = Some(i);
            }
            assert_eq!(find(&table[..=i], &key), latest);
        }
    }
}

#[test]
fn staging_and_cache_boundaries() {
    let widths = [
        0,
        1,
        10240,
        10241,
        262144,
        262145,
        1 << 20,
        10 << 20,
        (10 << 20) + 1,
        64 << 20,
        (64 << 20) + 1,
        u32::MAX,
    ];
    for fmt in 0..=15 {
        for width in widths {
            let image = Image {
                width,
                height: 1,
                chroma_width: 127,
                chroma_height: 1,
                fmt,
            };
            let layout = expected_layout(image).unwrap_or_default();
            for flags in 0..16 {
                let occupied = flags & 1 != 0;
                let pack = flags & 2 != 0;
                let capacity = if flags & 4 != 0 { 64 << 20 } else { 0 };
                let small = if flags & 8 != 0 { 10240 } else { 0 };
                let large = if flags & 8 != 0 { 4096 } else { 0 };
                let plan = stage(image, occupied);
                let storage = plan.place(Usage::new((0, 0), small, large), pack, capacity);
                if layout.size == 0 {
                    assert_eq!((plan.kind, storage.pool), (0, 0));
                    continue;
                }
                let need = layout.size as u32;
                assert_eq!(
                    (plan.bytes, plan.pitch, plan.alpha_offset, plan.alpha_pitch),
                    (need, layout.pitch, layout.offset, layout.second_pitch)
                );
                if need > 10 << 20 {
                    let allocated = if occupied || capacity >= need {
                        0
                    } else {
                        need.next_multiple_of(4 << 20)
                    };
                    assert_eq!(plan.kind, if occupied { 3 } else { 2 });
                    assert_eq!(storage.pool, if occupied { 0 } else { 4 });
                    assert_eq!(storage.allocate, allocated);
                } else {
                    let (pool, offset) = if !pack && need > 262144 {
                        (if large + need > 10 << 20 { 0 } else { 3 }, large)
                    } else if small + need > 1 << 20 {
                        (0, 0)
                    } else if small + need <= 10240 {
                        (1, 6144 + small)
                    } else {
                        (2, small)
                    };
                    assert_eq!((plan.kind, storage.pool), (1, pool));
                    if pool != 0 {
                        assert_eq!(storage.offset, offset);
                    }
                }
            }
        }
    }
}

#[test]
fn large_buffer_owners_and_cache_readers() {
    let mut buffers = core::array::from_fn(|_| Buffer::default());
    let handles = handles(&mut buffers);
    let mut pool = LargePool {
        buffers: [None; 8],
        slots: [None; 24],
        owners: [0; 8],
        next: 0,
    };
    let mut slots = [None; 24];
    for step in 0..512 {
        let i = step % 8;
        let slot = if step % 5 == 0 { 1 } else { step % 24 };
        let wait = slots.iter().position(|&b| b == handles[i]);
        assert_eq!(pool.wait_for(), wait.map(|n| n as u32));
        assert_eq!(pool.next as usize, i);
        if let Some(owner) = wait {
            slots[owner] = None;
        }
        slots[slot] = handles[i];
        pool.buffers[i] = handles[i];
        pool.bind(slot as u32);
        assert_eq!(pool.slots, slots);
    }
    for index in 0..=24 {
        let mut readers = [false; 24];
        if index < 24 {
            readers[index] = true;
        }
        for flags in 0..4 {
            let miss = flags & 1 != 0;
            let active = flags & 2 != 0;
            assert_eq!(
                drain_cache(miss, active, &readers),
                miss && (active || index < 24)
            );
        }
    }
}

#[test]
fn stream_buffer_budget() {
    let mut buffers = core::array::from_fn(|_| Buffer::default());
    let handles = handles(&mut buffers);
    let streams = StreamBuffers {
        compact: handles[0],
        vertex: handles[1],
        params: handles[2],
    };
    for mask in 0_u32..8 {
        let job: [Handle; 64] = core::array::from_fn(|i| {
            if i < 3 && mask & (1 << i) != 0 {
                handles[i]
            } else {
                handles[3]
            }
        });
        for count in 0..=64 {
            for bits in 0..4 {
                let vertex = if bits & 1 != 0 { 2048 } else { 0 };
                let params = if bits & 2 != 0 { 4096 } else { 0 };
                let used = Usage::new((vertex, params), 0, 0);
                // The compact page, dedicated vertex and parameter buffers
                // occupy bits 0, 1 and 2. Count each missing buffer only once.
                let needed = [0b001, 0b011, 0b101, 0b110][bits];
                let present = mask & ((1 << count.min(3)) - 1);
                let extra = (needed & !present).count_ones() as usize;
                assert_eq!(
                    streams.fits(&job[..count], used, 120, 1024),
                    count + 5 + extra <= 64
                );
            }
        }
    }
}

impl Buffer {
    pub(crate) fn flight_target(step: u32, map: Handle) -> Self {
        let mut name = [0; 32];
        name[..6].copy_from_slice(b"flight");
        Self {
            handle: step % 40 + 1,
            offset: step * 4096,
            size: 256,
            map,
            no_post_sync: step & 1 != 0,
            name,
            surface_id: 100 + step,
            ..Self::default()
        }
    }
}

impl super::UploadPool {
    #[cfg(native_compositor_unit)]
    pub(crate) fn with_compact(buffer: Handle) -> Self {
        let mut compact = [None; 24];
        compact[0] = buffer;
        Self {
            large: LargePool {
                buffers: [None; 8],
                owners: [0; 8],
                slots: [None; 24],
                next: 0,
            },
            small: [None; 24],
            attempted: [false; 24],
            cache: None,
            capacity: 0,
            compact,
        }
    }
}

impl Foreign {
    #[cfg(native_compositor_unit)]
    pub(crate) fn reset_count(&mut self) {
        self.count = 0;
    }

    pub(crate) fn flight_sources(count: u32) -> Self {
        Self {
            buffers: core::array::from_fn(|i| Buffer {
                handle: i as u32 + 1,
                size: if i % 5 == 0 {
                    u32::MAX
                } else {
                    1023 * (i as u32 + 1)
                },
                ..Buffer::default()
            }),
            generations: [0; 40],
            count,
        }
    }
}
