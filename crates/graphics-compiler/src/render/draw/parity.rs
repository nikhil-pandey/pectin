//! Ordered callbacks from mfrp_draw and rp_draw at dd643d6. Splitting
//! invalidates a job's texture copies, so texture binding must follow it.
use super::*;
use core::cell::Cell;

pub(crate) fn batch() {
    use Step::*;
    let batch = Batch {
        samples: 1,
        pass_samples: 1,
        targets: 2,
        layers: 2,
        reads_addresses: [true, false],
        vertex_read_only: true,
        fragment_read_only: true,
        fixed_position: true,
        stencil: true,
        front_compare: 7,
        back_compare: 7,
        front_pass: 2,
        back_pass: 2,
        depth_compare: 7,
        front_mask: 5,
        back_mask: 4,
        depth_write: true,
        pass_format: 0,
        pipeline_format: 0,
        first_attached: false,
        depth_bounds: false,
    };
    let actions = [
        (NonEmpty, 0, 1),
        (Prepare, 0, 1),
        (ValuesVariant, 0, 0),
        (GeneralVariant, 0, 1),
        (Lock, 0, 0),
        (Params, 0, 1),
        (BindVertex, 0, 1),
        (BindFragment, 0, 1),
        (BindUsed, 1, 1),
        (Targets, 0, 2),
        (Viewport, 0, 1),
        (Visibility, 0, 17),
        (Counter, 16, 1),
        (Vertices, 0, 1),
        (SplitResources, 0, 1),
        (BindTexture, 0, 1),
        (BindTexture, 1, 1),
        (HasRoom, 66048, 1),
        (Buffers, 0, 64),
        (Encode, 0, 1),
        (BoundsSlot, 0, 64),
        (Fixed, 63, 0),
        (Clip, 63, 0),
        (Finish, 1, 0),
        // Fail before allocating the second subdraw. Never try the third.
        (NonEmpty, 0, 1),
        (Prepare, 0, 1),
        (ValuesVariant, 0, 0),
        (GeneralVariant, 0, 0),
        (Lock, 0, 0),
        (Finish, 0, 0),
    ];
    let index = Cell::new(0_usize);
    let mut steps = Vec::new();
    let ok = batch.run(
        |step| {
            assert!(steps.len() < 9);
            steps.push(step);
        },
        |step, arg| {
            let (expected, argument, result) = actions[index.get()];
            assert_eq!((step, arg), (expected, argument));
            index.set(index.get() + 1);
            result
        },
        || {
            assert_eq!(actions[index.get()].0, SplitResources);
            Budget {
                draws: 2,
                units: 2,
                buffers: 60,
                new_buffers: 2,
                new_copies: 2,
                transient_depth: true,
                ..Default::default()
            }
        },
        |_| panic!("unexpected draw report"),
    );
    assert!(!ok);
    assert_eq!(index.get(), actions.len());
    assert_eq!(steps, &stencil_draws(5, 4, true).steps[..2]);

    let invalid = Batch {
        back_pass: 1,
        ..batch
    };
    let reported = Cell::new(false);
    let ok = invalid.run(
        |_| panic!("stencil before validation"),
        |_, _| panic!("draw before validation"),
        || panic!("budget before validation"),
        |error| {
            assert!(matches!(error, Error::Stencil));
            assert!(!reported.replace(true));
        },
    );
    assert!(!ok && reported.get());
}
