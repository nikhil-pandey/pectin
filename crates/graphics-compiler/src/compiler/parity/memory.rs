use crate::compiler::{
    Access, BufferAction, ImageBlock, MemoryStatus, Scratch, Usage, image_end, memory, place,
};
use core::array::from_fn;

// Imageblock dimensions and threadgroup storage at 37aced6.
pub(super) fn imageblocks() {
    let sizes = [0, 1, 15, 16, 17, 32752, 32768, 32769, u32::MAX];
    for i in 0..65536 {
        let threads = [i % 33, i % 31, 1];
        let block = ImageBlock {
            width: if i & 1 != 0 { i % 1031 } else { 0 },
            height: if i & 2 != 0 { i % 1027 } else { 0 },
            min_width: if i & 4 != 0 { 8 } else { 0 },
            min_height: if i & 8 != 0 { 16 } else { 0 },
            pixel_bytes: if i & 16 != 0 { 4 } else { 0 },
            base: i % 53,
            tile: i & 32,
        };
        let mask = if i & 64 != 0 {
            1 << (i % 31)
        } else if i & 128 != 0 {
            0x40000005
        } else {
            0
        };
        let lengths: [(_, _); 31] = from_fn(|n| {
            (
                sizes[(i as usize + n) % 9],
                if i & 256 != 0 { n as u32 + 1 } else { 0 },
            )
        });
        let mut own = i % 300;
        let m = memory(block, threads, own, mask, |n| lengths[n]);
        if block.tile != 0 && (block.width == 0 || block.height == 0) {
            assert!(matches!(m.status, MemoryStatus::MissingTileSize));
            continue;
        }
        if block.pixel_bytes != 0 || block.tile != 0 {
            let mut w = if block.width != 0 {
                block.width
            } else {
                threads[0]
            };
            let mut h = if block.height != 0 {
                block.height
            } else {
                threads[1]
            };
            w = w.max(block.min_width);
            h = h.max(block.min_height);
            assert_eq!((m.width, m.height), (w, h));
            if w == 0 || h == 0 || w > 1024 || h > 1024 {
                assert!(matches!(m.status, MemoryStatus::InvalidDimensions));
                continue;
            }
            if block.pixel_bytes != 0 {
                own = block.base + ((w * h * block.pixel_bytes + 15) & !15);
                assert_eq!(image_end(block.base, w, h, block.pixel_bytes), own);
            }
        } else {
            assert_eq!((m.width, m.height), (0, 0));
        }
        let mut total = (own + 15) & !15;
        let mut status = MemoryStatus::Ready;
        for (n, &(bound, required)) in lengths.iter().enumerate() {
            if mask & (1 << n) == 0 {
                assert_eq!(m.lengths[n], 0);
                continue;
            }
            let len = bound.max(required);
            if len == 0 {
                status = MemoryStatus::MissingLength;
                assert_eq!(m.slot, n as u32);
                break;
            }
            let len = len.wrapping_add(15) & !15;
            total = total.wrapping_add(len);
            if len > 32768 || total > 32768 {
                status = MemoryStatus::OverLimit;
                assert_eq!((m.slot, m.length), (n as u32, len));
                break;
            }
            assert_eq!(u32::from(m.lengths[n]), len);
        }
        assert_eq!(m.total, total);
        if matches!(status, MemoryStatus::Ready) {
            let layout = place(own + 16, &m.lengths);
            let mut offset = (own + 16 + 15) & !15;
            for (start, length) in layout.offsets.into_iter().zip(m.lengths) {
                assert_eq!(start, offset);
                offset += u32::from(length);
            }
            assert_eq!(layout.total, offset);
        }
        assert_eq!(m.status as u32, status as u32);
    }
}

// Four consecutive declarations exercise alignment, exhausted space and
// sharing the zero binding, following mfcs_dispatch at c4ebfd5.
pub(super) fn buffers() {
    use BufferAction::*;
    let mut checked = 0;
    for length in [1, 255, 256, 257, 4096, 56832, 56833, 60928, 60929, u32::MAX] {
        for sequence in 0..4096 {
            let mut scratch = Scratch {
                next: 4512,
                zero: 0,
            };
            let mut next = 4608;
            let mut zero = 0;
            for slot in 0..4 {
                let kind = (sequence >> (3 * slot)) & 7;
                let client = matches!(kind, 3 | 4);
                let used = kind != 0;
                let written = matches!(kind, 2 | 4);
                let bytes = match kind {
                    5 => 1,
                    6 => 4096,
                    7 => length,
                    _ => 0,
                };
                let offset = 29 * slot;
                let size = if kind == 3 { 0 } else { 89 };
                let b = scratch.bind(bytes, client, offset, size, used, written);
                checked += 1;
                if bytes != 0 {
                    if bytes > 65536 - next {
                        assert!(matches!(b.action, TooLarge));
                        break;
                    }
                    assert!(matches!(b.action, Copy));
                    assert_eq!((b.offset, b.size), (next, bytes));
                    next = (next + bytes + 255) & !255;
                } else if client {
                    assert!(matches!(b.action, Client));
                    assert_eq!((b.offset, b.size), (offset, size));
                } else if !written && (!used || zero != 0 || next + 4096 <= 65536) {
                    if used && zero == 0 {
                        assert!(matches!(b.action, Clear));
                        zero = next;
                        next += 4096;
                    } else {
                        assert!(matches!(b.action, Reuse));
                    }
                    assert_eq!((b.offset, b.size), (zero, 4096));
                } else {
                    assert!(matches!(b.action, Unbound));
                    break;
                }
                assert_eq!(((scratch.next + 255) & !255, scratch.zero), (next, zero));
            }
        }
    }
    println!("PASS {checked} compute buffer bindings");
}

pub(super) fn usage() {
    use Access::*;
    let names = [
        "",
        "shared_atomic",
        "shuffle",
        "ballot",
        "vote_any",
        "quad_broadcast",
        "load_subgroup_size",
        "other",
        "shared_subgroup",
    ];
    let mut checked = 0;
    for flags in 0..32 {
        for index in 0..96 {
            let mut u = Usage::new(flags & 1, flags & 2);
            assert_eq!(u.retile_ok, flags & 3 == 0);
            assert!(u.coarsen_ok);
            u.barriers(flags & 4 != 0, flags & 8 != 0, flags & 16 != 0);
            u.barriers(false, false, false);
            assert_eq!(u.has_barrier, flags & 4 != 0);
            assert_eq!(u.bar_in_loop, flags & 8 != 0);
            assert_eq!(u.bar_if_phi, flags & 16 != 0);
            assert_eq!(u.coarsen_ok, flags & 16 == 0);
            let bit = 1 << (index & 31);
            u.track(Query, Some(index), 0, &[]);
            assert_eq!((u.tex_query_mask, u.tex_read_mask, u.smp_mask), (bit, 0, 0));
            u.track(Fetch, Some(index), 0, &[]);
            assert_eq!((u.tex_read_mask, u.smp_mask), (bit, 0));
            u.track(Sample, Some(index + 1), index + 2, &[]);
            assert_eq!(u.tex_read_mask, bit | (1 << ((index + 1) & 31)));
            assert_eq!(u.smp_mask, 1 << ((index + 2) & 31));
            u.track(ImageStore, None, 0, &[]);
            assert_eq!(u.tex_write_mask, 0);
            u.track(ImageStore, Some(index), 0, &[]);
            assert_eq!(u.tex_write_mask, bit);
            u.track(BufferRead, (flags & 1 != 0).then_some(index), 0, &[]);
            assert_eq!(u.buf_write_mask, 0);
            assert_eq!(u.buf_used_mask, if flags & 1 != 0 { bit } else { u32::MAX });
            u.track(BufferWrite, (flags & 2 != 0).then_some(index), 0, &[]);
            assert_eq!(
                u.buf_write_mask,
                if flags & 2 != 0 { bit } else { u32::MAX }
            );
            assert_eq!(u.buf_used_mask, if flags & 3 == 3 { bit } else { u32::MAX });
            let n = index as usize % 9;
            u.track(Other, None, 0, names[n].as_bytes());
            assert_eq!(u.has_subgroup, n >= 2 && n != 7);
            assert_eq!(u.retile_ok, flags & 3 == 0 && matches!(n, 0 | 7));
            u.track(Local, None, 0, &[]);
            assert!(!u.retile_ok);
            u.track(Subgroup, None, 0, &[]);
            assert!(!u.retile_ok && u.has_subgroup);
            checked += 1;
        }
    }
    println!("PASS {checked} resource and barrier sequences");
}
