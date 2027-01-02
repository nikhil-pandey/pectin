//! Preserve the last occupied color slot, late resolve and pool retry from 2114b54.
use super::{Attachment, Descriptor, Status, Surface};
use crate::pass::parity::{Geometry, check};
use core::cell::RefCell;

const ALLOCATE: u8 = 4;
const ACQUIRE: u8 = 5;
const RETIRE: u8 = 6;
const START: u8 = 7;

fn begin(desc: &Descriptor, fail: usize, order: &[u8], message: &str) {
    let events = RefCell::new(Vec::new());
    let record = |event| {
        let mut steps = events.borrow_mut();
        assert!(steps.len() < 12);
        steps.push(event);
        steps.len() != fail
    };
    let mut attempts = 0;
    let mut all_load = false;
    let error = desc.begin(
        &Geometry,
        |plan| {
            assert_eq!((plan.samples, plan.layers), (4, 1));
            assert!(plan.has_depth && plan.has_stencil);
            record(ALLOCATE).then_some(())
        },
        |(), kind, index, attachment, target| {
            assert!(matches!(target.status, Status::Ready));
            match kind {
                Surface::Color => assert!(matches!(index, 1 | 7) && attachment.handle == index),
                Surface::Resolve => {
                    assert!(index == 1 && attachment.resolve_handle == 9 && !target.store)
                }
                Surface::Depth => assert_eq!((index, attachment.pixel_format), (0, 252)),
                Surface::Stencil => assert_eq!((index, attachment.pixel_format), (1, 253)),
            }
            record(kind as u8)
        },
        |(), count| {
            assert_eq!(count, 8);
            record(ACQUIRE);
            attempts += 1;
            attempts == 2
        },
        || record(RETIRE),
        |(), load| {
            all_load = load;
            record(START)
        },
    );
    assert_eq!(events.into_inner(), order);
    check(error, message);
    if message.is_empty() {
        assert_eq!(all_load, desc.color[7].load == 1);
    }
}

pub(crate) fn creation() {
    use Surface::*;
    let order = [
        ALLOCATE,
        Color as u8,
        Resolve as u8,
        Color as u8,
        ACQUIRE,
        RETIRE,
        ACQUIRE,
        Depth as u8,
        Stencil as u8,
        START,
    ];
    let a = Attachment {
        width: 16,
        height: 16,
        pitch: 128,
        pixel_format: 70,
        handle: 1,
        va: 4096,
        load: 1,
        ..Attachment::default()
    };
    let mut d = Descriptor {
        width: 16,
        height: 16,
        samples: 4,
        depth: a,
        stencil: a,
        ..Descriptor::default()
    };
    d.color[1] = a;
    d.color[7] = a;
    d.color[7].handle = 7;
    d.color[1].resolve_handle = 9;
    d.color[1].resolve_va = 8192;
    d.color[1].resolve_pitch = 64;
    d.depth.pixel_format = 252;
    d.stencil.pixel_format = 253;
    for load in 0..=2 {
        d.color[7].load = load;
        begin(&d, 0, &order, "");
        for (index, event) in order.into_iter().enumerate() {
            let message = match event {
                ACQUIRE => continue,
                RETIRE => "too many render passes in flight",
                START => "render job set-up failed (16x16, 8 targets)",
                _ => "out of memory",
            };
            begin(&d, index + 1, &order[..=index], message);
        }
    }
    d.color[1].resolve = 1;
    d.color[1].resolve_handle = 0;
    begin(
        &d,
        0,
        &order[..2],
        "colour attachment 1: multisample resolve without a resolve texture",
    );
}
