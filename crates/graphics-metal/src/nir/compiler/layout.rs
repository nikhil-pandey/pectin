//! Fixed V3D 7.1 compiler keys and program metadata from native/fixed.c at 34d96eee.
//! Mesa 26.3.2 src/broadcom/{common/v3d_device_info.h,compiler/v3d_compiler.h}.
//! Copyright © 2016 Broadcom. SPDX-License-Identifier: MIT.
//! See third_party/licenses/mesa.txt.

use super::{Program, Ptr, Stage};
use core::mem::{MaybeUninit, offset_of};

#[repr(C)]
pub(super) struct DeviceInfo {
    version: u8,
    revision: u8,
    compatible: u8,
    counters: u8,
    vpm_bytes: i32,
    qpus: i32,
    features: [u8; 4],
    clipper: f32,
    readahead: u32,
    page_bytes: u32,
    limits: [u8; 8],
}

impl DeviceInfo {
    // The host compiler targets the pinned V3D 7.1 profile. Runtime
    // discovery belongs to the device, which never links this tool.
    pub(super) fn fixed() -> Self {
        Self {
            version: 71,
            revision: 7,
            compatible: 7,
            counters: 0,
            vpm_bytes: 16384,
            qpus: 16,
            features: [0; 4],
            clipper: 64.0,
            readahead: 1024,
            page_bytes: 4096,
            limits: [0; 8],
        }
    }
}

// The fixed programs leave sampler, robustness, blend and unused slot
// fields zero. Include every padding byte in the compiler keys.
#[repr(C)]
#[derive(Default)]
struct BaseKey {
    samplers: u32,
    last_geometry: bool,
    flags: [u8; 7],
}

#[repr(C)]
struct VertexKey {
    base: BaseKey,
    outputs: [u8; 64],
    count: u8,
    swap_and_padding: [u8; 7],
    coordinate: bool,
    flags: [u8; 3],
}

#[repr(C)]
struct FragmentKey {
    base: BaseKey,
    raster: [u8; 10],
    colors: u8,
    swap: u8,
    formats_and_blends: [u8; 260],
    logic_op: u32,
    flags: [u8; 8],
}

pub(super) fn with_key<T>(
    stage: Stage,
    fragment: Option<&Program>,
    compile: impl FnOnce(Ptr) -> T,
) -> T {
    if let Some(fragment) = fragment {
        assert!(stage == Stage::Vertex && fragment.stage == Stage::Fragment);
    }
    match stage {
        Stage::Vertex => {
            let mut key = VertexKey {
                base: BaseKey {
                    last_geometry: true,
                    ..BaseKey::default()
                },
                outputs: [0; 64],
                count: 0,
                swap_and_padding: [0; 7],
                coordinate: fragment.is_none(),
                flags: [0; 3],
            };
            if let Some(fragment) = fragment {
                // SAFETY: Only a successfully compiled fragment can reach
                // this link. Its live metadata owns count initialized slots.
                unsafe {
                    let fs = fragment.info.cast::<FragmentData>();
                    key.count = (*fs).inputs;
                    let count = usize::from(key.count);
                    assert!(count <= key.outputs.len());
                    core::ptr::copy_nonoverlapping(
                        (&raw const (*fs).slots).cast::<u8>(),
                        key.outputs.as_mut_ptr(),
                        count,
                    );
                }
            }
            compile((&raw mut key).cast())
        }
        Stage::Fragment => {
            let mut key = FragmentKey {
                base: BaseKey::default(),
                raster: [0; 10],
                colors: 1,
                swap: 1,
                formats_and_blends: [0; 260],
                logic_op: 12, // PIPE_LOGICOP_COPY
                flags: [0; 8],
            };
            compile((&raw mut key).cast())
        }
        Stage::Compute => {
            let mut key = BaseKey::default();
            compile((&raw mut key).cast())
        }
    }
}

#[repr(C)]
pub(super) struct ProgramData {
    pub(super) kinds: *const u32,
    pub(super) values: *const u32,
    pub(super) uniforms: u32,
    _counters: [MaybeUninit<u8>; 25],
    threads: u8,
    single_segment: u8,
    _flags: [MaybeUninit<u8>; 9],
}

#[repr(C)]
struct FragmentData {
    _base: [MaybeUninit<u64>; 7],
    _primitive: MaybeUninit<u8>,
    slots: [MaybeUninit<u8>; 64],
    _interpolation: [MaybeUninit<u8>; 39],
    inputs: u8,
    writes_z: u8,
    _fep: MaybeUninit<u8>,
    disable_ez: u8,
    center_w: u8,
    implicit: u8,
    wait: u8,
    _msaa: MaybeUninit<u8>,
}

#[repr(C)]
struct VertexPrefix {
    _base: [MaybeUninit<u64>; 7],
    _flags: [MaybeUninit<u8>; 3],
    attributes: [u8; 4],
    _remaining: [MaybeUninit<u8>; 13],
    input: u32,
    output: u32,
    separate_segments: bool,
}

#[repr(C)]
#[derive(Default)]
pub(super) struct Vpm {
    as_: u32,
    geometry: [u32; 4],
    ve: u32,
    width: u32,
}

impl Program {
    /// # Safety
    /// The live program must own Mesa metadata matching its compiled stage.
    pub(super) unsafe fn read_state(&mut self) {
        // SAFETY: Only the common prefix is shared between stages. The
        // fragment-only flags remain zero for the two other stages.
        unsafe {
            self.state[0] = (*self.info).threads.into();
            self.state[1] = (*self.info).single_segment.into();
            self.state[4] = 1;
            self.state[5] = 1;
            if self.stage == Stage::Fragment {
                let fs = self.info.cast::<FragmentData>();
                self.state[6..12].copy_from_slice(&[
                    (*fs).inputs.into(),
                    (*fs).writes_z.into(),
                    (*fs).disable_ez.into(),
                    (*fs).center_w.into(),
                    (*fs).wait.into(),
                    (*fs).implicit.into(),
                ]);
            }
        }
    }

    /// # Safety
    /// Retain this vertex program and supply its successful VPM layout.
    pub(super) unsafe fn vertex_state(&mut self, layout: Vpm) {
        let vs = self.info.cast::<VertexPrefix>();
        // SAFETY: Both coordinate and render shaders use vertex metadata.
        // Only the first four attribute widths enter a resident program.
        unsafe {
            self.state[2] = if (*vs).separate_segments {
                (*vs).input
            } else {
                0
            };
            self.state[3] = (*vs).output;
            self.state[4] = layout.as_;
            self.state[5] = layout.ve;
            self.state[12..16].copy_from_slice(&(*vs).attributes.map(u32::from));
        }
    }
}

const _: () = {
    assert!(size_of::<DeviceInfo>() == 36 && align_of::<DeviceInfo>() == 4);
    assert!(offset_of!(DeviceInfo, version) == 0 && offset_of!(DeviceInfo, revision) == 1);
    assert!(offset_of!(DeviceInfo, compatible) == 2 && offset_of!(DeviceInfo, vpm_bytes) == 4);
    assert!(offset_of!(DeviceInfo, qpus) == 8 && offset_of!(DeviceInfo, clipper) == 16);
    assert!(offset_of!(DeviceInfo, readahead) == 20 && offset_of!(DeviceInfo, page_bytes) == 24);
    assert!(size_of::<BaseKey>() == 12 && align_of::<BaseKey>() == 4);
    assert!(offset_of!(BaseKey, last_geometry) == 4);
    assert!(size_of::<VertexKey>() == 88 && align_of::<VertexKey>() == 4);
    assert!(offset_of!(VertexKey, base) == 0 && offset_of!(VertexKey, outputs) == 12);
    assert!(offset_of!(VertexKey, count) == 76 && offset_of!(VertexKey, coordinate) == 84);
    assert!(size_of::<FragmentKey>() == 296 && align_of::<FragmentKey>() == 4);
    assert!(offset_of!(FragmentKey, base) == 0 && offset_of!(FragmentKey, colors) == 22);
    assert!(offset_of!(FragmentKey, swap) == 23 && offset_of!(FragmentKey, logic_op) == 284);
    assert!(size_of::<ProgramData>() == 56 && align_of::<ProgramData>() == 8);
    assert!(offset_of!(ProgramData, kinds) == 0 && offset_of!(ProgramData, values) == 8);
    assert!(offset_of!(ProgramData, uniforms) == 16 && offset_of!(ProgramData, threads) == 45);
    assert!(offset_of!(ProgramData, single_segment) == 46);
    assert!(size_of::<FragmentData>() == 168 && align_of::<FragmentData>() == 8);
    assert!(offset_of!(FragmentData, slots) == 57 && offset_of!(FragmentData, inputs) == 160);
    assert!(
        offset_of!(FragmentData, writes_z) == 161 && offset_of!(FragmentData, disable_ez) == 163
    );
    assert!(offset_of!(FragmentData, center_w) == 164 && offset_of!(FragmentData, implicit) == 165);
    assert!(offset_of!(FragmentData, wait) == 166);
    assert!(align_of::<VertexPrefix>() == 8 && offset_of!(VertexPrefix, attributes) == 59);
    assert!(offset_of!(VertexPrefix, input) == 76 && offset_of!(VertexPrefix, output) == 80);
    assert!(offset_of!(VertexPrefix, separate_segments) == 84);
    assert!(size_of::<Vpm>() == 28 && align_of::<Vpm>() == 4);
    assert!(offset_of!(Vpm, as_) == 0 && offset_of!(Vpm, ve) == 20);
};
