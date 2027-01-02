//! Attribute selection and binding from mfcs.c at 6867c23.
use super::super::*;

// Each row contains the Metal formats for one through four components.
// Return the native mf_attr_type and its unnormalized float conversion.
fn format(metal: u8) -> (u8, u8, u8) {
    for (kind, scaled, formats) in [
        (0, 0, [28, 29, 30, 31]),
        (1, 0, [53, 25, 26, 27]),
        (9, 10, [45, 1, 2, 3]),
        (11, 12, [46, 4, 5, 6]),
        (2, 0, [47, 7, 8, 9]),
        (3, 0, [48, 10, 11, 12]),
        (8, 13, [49, 13, 14, 15]),
        (14, 15, [50, 16, 17, 18]),
        (4, 0, [51, 19, 20, 21]),
        (5, 0, [52, 22, 23, 24]),
        (6, 16, [36, 37, 38, 39]),
        (7, 17, [32, 33, 34, 35]),
    ] {
        if let Some(i) = formats.iter().position(|&f| f == metal) {
            return (kind, scaled, i as u8 + 1);
        }
    }
    match metal {
        40 => (19, 0, 4),
        41 => (18, 0, 4),
        _ => (0, 0, 0),
    }
}

pub(super) fn inputs() {
    use InputError::*;
    let mut descriptor = crate::render_ffi::parity::descriptor();
    let d = &mut descriptor.state;
    d.has_vertex_desc = 1;
    let mut stages = ShaderInputs {
        vertex: true,
        fragment: true,
        ..Default::default()
    };
    for i in 0..16 {
        d.attr[i].format = if i % 2 != 0 { 3 } else { 31 };
        d.attr[i].buffer = i as u8;
        d.layout[i].step_function = 1;
    }
    let mut indirect = false;
    for mask in 0..=u32::from(u16::MAX) {
        stages.vertex_inputs = mask;
        let (status, accepted) = check(stages, &descriptor, indirect);
        assert_eq!(status.error, Ready);
        assert_eq!(accepted, mask);
    }
    stages.vertex = false;
    stages.deferred = true;
    stages.msaa = true;
    stages.alpha_to_coverage = true;
    stages.alpha_to_one = true;
    stages.fetch = 2;
    stages.outputs = 2;
    indirect = true;
    descriptor.state.has_vertex_desc = 0;
    descriptor.state.attr[4].format = 0;
    descriptor.state.layout[4].step_function = 0;

    for error in [
        WrongStages,
        IndirectResources,
        MissingColor,
        AlphaOutputs,
        MultisampleFetch,
        MissingDescriptor,
        UnsupportedFormat,
        ConstantStep,
    ] {
        let (status, accepted) = check(stages, &descriptor, indirect);
        assert_eq!(status.error, error);
        assert_eq!(
            accepted,
            if matches!(error, UnsupportedFormat | ConstantStep) {
                15
            } else {
                0
            }
        );
        match error {
            WrongStages => stages.vertex = true,
            IndirectResources => indirect = false,
            MissingColor => {
                assert_eq!(status.index, 1);
                descriptor.state.color[1].pixel_format = 70;
            }
            AlphaOutputs => stages.alpha_to_one = false,
            MultisampleFetch => stages.msaa = false,
            MissingDescriptor => descriptor.state.has_vertex_desc = 1,
            UnsupportedFormat => {
                assert_eq!(status.index, 4);
                descriptor.state.attr[4].format = 31;
            }
            ConstantStep => assert_eq!(status.index, 4),
            Ready => unreachable!(),
        }
    }
}

fn check(
    stages: ShaderInputs,
    d: &crate::render_ffi::Descriptor,
    indirect: bool,
) -> (InputStatus, u32) {
    let mut accepted = 0;
    let status = crate::render_ffi::parity::inputs(stages, d, indirect, |loc, kind, components| {
        assert!(loc < 16 && accepted < (1 << loc));
        let (original, scaled, n) = format(d.state.attr[usize::from(loc)].format);
        assert_eq!(components, n);
        assert_eq!(
            kind,
            if scaled != 0 && loc & 1 != 0 {
                scaled
            } else {
                original
            }
        );
        accepted |= 1 << loc;
    });
    (status, accepted)
}

pub(super) fn vertex() {
    use VertexStatus::*;
    for f in 0..=255 {
        let actual = vertex_format(f);
        assert_eq!((actual.kind, actual.scaled, actual.components), format(f));
    }
    let buffers = [30, 0, 0, 5, 30, 17, 8, 17, 9];
    let mut indices = [0; 16];
    indices[..buffers.len()].copy_from_slice(&buffers);
    for mode in 0..32 {
        let layouts: [VertexLayout; 31] = core::array::from_fn(|i| VertexLayout {
            stride: if mode & 4 != 0 {
                u32::MAX
            } else {
                12 * i as u32
            },
            step_function: mode & 3,
            step_rate: if mode & 8 != 0 {
                0
            } else if mode & 16 != 0 {
                u32::MAX
            } else {
                7
            },
        });
        let (draw, calls) = crate::pass_ffi::parity::vertices(
            buffers.len() as u32,
            &indices,
            layouts,
            false,
            false,
        );
        assert_eq!(draw.status, Full);
        assert_eq!(calls.len(), 5);
        let mut binding = VertexBinding::default();
        let mut slots = [None; 5];
        for (i, buffer) in buffers.into_iter().enumerate() {
            let layout = layouts[usize::from(buffer)];
            let dynamic_stride = 512 + u32::from(buffer);
            binding = binding.bind(buffer, layout, dynamic_stride);
            let slot = slots.iter().position(|&s| s.is_none() || s == Some(buffer));
            assert_eq!(binding.slot, slot.map_or(255, |k| k as u8));
            let Some(slot) = slot else {
                assert_eq!(draw.count as usize, i);
                break;
            };
            assert_eq!(draw.slots[i] as usize, slot);
            assert_eq!(draw.divisors[i], binding.divisor);
            assert_eq!(calls[slot], (buffer, binding.stride));
            assert_eq!(binding.fresh, slots[slot].is_none());
            slots[slot] = Some(buffer);
            assert_eq!(
                binding.stride,
                if layout.stride == u32::MAX {
                    dynamic_stride
                } else {
                    layout.stride
                }
            );
            assert_eq!(
                binding.divisor,
                if layout.step_function == 2 {
                    layout.step_rate.max(1)
                } else {
                    0
                }
            );
        }
    }
    let mut indices = [0; 16];
    indices[..4].copy_from_slice(&[0, 0, 1, 2]);
    for (count, fail, status, expected_count) in [
        (3, false, Ready, 3),
        (4, false, Unbound, 3),
        (4, true, UploadFailed, 2),
    ] {
        let (draw, calls) = crate::pass_ffi::parity::vertices(
            count,
            &indices,
            [VertexLayout::default(); 31],
            true,
            fail,
        );
        assert_eq!(draw.status, status);
        assert_eq!(draw.count, expected_count);
        assert_eq!(calls.len(), 2);
        match status {
            Ready => assert_eq!(draw.slots[..3], [0, 0, 1]),
            Unbound => assert_eq!(draw.buffer, 2),
            _ => {}
        }
    }
}
