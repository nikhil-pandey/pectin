//! Draw packets, residency and partial writes from tests/graphics/draw_parity.c
//! at cbfb63c9. The shader metadata follows Mesa 26.3.2 v3d_compiler.h.
//! Copyright © 2016 Broadcom. SPDX-License-Identifier: MIT.
//! See third_party/licenses/mesa.txt.

use super::{encode, new_bos};
use crate::abi::{Buffer, Device, DeviceInfo, ProgramData, UniformList};
use crate::job::draw::{Draw, fixture};
use crate::job::render::Job;
use crate::job::{Surface, uif_surface};
use crate::reference_commands::List;
use crate::shader::RenderPipeline;
use core::mem::{offset_of, size_of, zeroed};
use core::ptr::{self, null_mut};
use std::{vec, vec::Vec};

#[path = "draw_binning.rs"]
mod binning;
#[path = "draw_records.rs"]
mod records;

// Keep the native shader metadata reader in the path under comparison.
// job_packets.c checks the stage suffixes and the clipper granularity.
#[repr(C)]
struct Vertex {
    base: ProgramData,
    iid: bool,
    biid: bool,
    vid: bool,
    sizes: [u8; 16],
    input: u32,
    output: u32,
    separate: bool,
    cache: u8,
    point: bool,
    locations: [i32; 64],
}

#[repr(C)]
struct Fragment {
    base: ProgramData,
    pid: bool,
    slots: [u8; 64],
    flat: [u32; 3],
    noperspective: [u32; 3],
    centroid: [u32; 3],
    inputs: u8,
    writes_z: bool,
    from_fep: bool,
    disable_ez: bool,
    center_w: bool,
    implicit: bool,
    wait: bool,
    per_sample: bool,
}

#[repr(C)]
struct Geometry {
    base: ProgramData,
    pid: bool,
    sizes: [u8; 16],
    inputs: u8,
    slots: [u8; 64],
    output: u32,
    simd: u8,
    primitive: u8,
    invocations: u8,
    point: bool,
}

#[repr(C)]
struct Info {
    version: u8,
    config: [u8; 15],
    granularity: f32,
    limits: [u8; 16],
}

const _: () = {
    assert!(size_of::<Info>() == size_of::<DeviceInfo>() && offset_of!(Info, granularity) == 16);
    assert!(size_of::<Vertex>() == 344 && offset_of!(Vertex, sizes) == 59);
    assert!(offset_of!(Vertex, input) == 76 && offset_of!(Vertex, point) == 86);
    assert!(size_of::<Fragment>() == 168 && offset_of!(Fragment, flat) == 124);
    assert!(offset_of!(Fragment, inputs) == 160 && offset_of!(Fragment, wait) == 166);
    assert!(size_of::<Geometry>() == 152 && offset_of!(Geometry, invocations) == 146);
};

struct Inputs {
    cs: Vertex,
    vs: Vertex,
    fs: Fragment,
    gs_bin: Geometry,
    gs: Geometry,
    pipeline: RenderPipeline,
    draw: Draw,
    info: Info,
    dev: Device,
}

impl Inputs {
    fn reset(bos: &[*mut Buffer; 210]) -> Self {
        // SAFETY: All records consist of raw pointers, integers, flags,
        // floating-point values and opaque bytes. Every field accepts zero.
        let mut inputs: Self = unsafe { zeroed() };
        inputs.info.version = 71;
        inputs.info.granularity = 64.0;
        // The device retains this flag from the last of the 512 packet cases.
        inputs.dev.has_draw_index_record = true;
        inputs.cs.base.threads = 4;
        inputs.cs.output = 2;
        inputs.vs.base.single_seg = 1;
        inputs.vs.input = 1;
        inputs.vs.output = 5;
        inputs.fs.base.threads = 4;
        inputs.fs.base.single_seg = 1;
        inputs.fs.inputs = 48;
        inputs.gs_bin.base.threads = 4;
        inputs.gs.base.single_seg = 1;
        inputs.gs.invocations = 5;
        let p = &mut inputs.pipeline;
        p.cs.bo = bos[2];
        p.vs.bo = bos[3];
        p.fs.bo = bos[4];
        p.cs.code_offset = 64;
        p.vs.code_offset = 128;
        p.fs.code_offset = 192;
        p.gs_bin.bo = bos[5];
        p.gs.bo = bos[6];
        p.vpm_bin_as = 2;
        p.vpm_bin_vc = 3;
        p.vpm_bin_ve = 4;
        p.vpm_as = 5;
        p.vpm_vc = 6;
        p.vpm_ve = 7;
        p.vpm_bin_gd = 13;
        p.vpm_bin_gv = 1;
        p.vpm_gd = 31;
        p.vpm_gv = 2;
        p.spill_bo = bos[7];
        p.spill_size_per_thread = 1024;
        inputs.draw = Draw::reset_input();
        inputs
    }

    fn bind(&mut self) {
        self.dev.devinfo = (&raw mut self.info).cast();
        self.pipeline.cs.prog_data = (&raw mut self.cs).cast();
        self.pipeline.vs.prog_data = (&raw mut self.vs).cast();
        self.pipeline.fs.prog_data = (&raw mut self.fs).cast();
        self.pipeline.gs_bin.prog_data = (&raw mut self.gs_bin).cast();
        self.pipeline.gs.prog_data = (&raw mut self.gs).cast();
        self.draw.pipeline = &raw const self.pipeline;
    }

    fn packet(&mut self, n: u32) {
        self.dev.has_draw_index_record = n & 1 != 0;
        let p = &mut self.pipeline;
        p.has_gs = n & 2 != 0;
        p.msaa = !p.has_gs && n & 4 != 0;
        p.sample_rate = p.msaa && n & 8 != 0;
        p.blend_enable = n & 16 != 0;
        p.gs_prim = [2, 3, 2, 1, 1, 0][(n / 4 % 6) as usize];
        p.vpm_bin_gs_width = [1, 4, 8, 16][(n / 4 % 4) as usize];
        p.vpm_gs_width = [1, 4, 8, 16][(n / 8 % 4) as usize];
        self.cs.vid = n & 4 != 0;
        self.cs.iid = n & 8 != 0;
        self.cs.biid = n & 16 != 0;
        self.vs.vid = n & 32 != 0;
        self.vs.iid = n & 64 != 0;
        self.vs.biid = n & 128 != 0;
        self.cs.point = n & 256 != 0;
        self.vs.point = self.cs.point;
        self.gs.point = n & 8 != 0;
        self.gs_bin.point = self.gs.point;
        self.gs_bin.pid = n & 16 != 0;
        self.gs.pid = n & 32 != 0;
        self.fs.writes_z = n & 4 != 0;
        self.fs.disable_ez = n & 8 != 0;
        self.fs.pid = n & 64 != 0;
        self.fs.center_w = n & 32 != 0;
        self.fs.wait = n & 128 != 0;
        self.fs.implicit = n & 256 != 0;
        if n & 16 != 0 {
            self.fs.flat = [0, 0x123456, 0x9876];
            self.fs.noperspective[0] = 0xabcdef;
            self.fs.centroid[2] = 0x5aa5;
        }
        p.num_vattrs = n % 17;
        for i in 0..p.num_vattrs as usize {
            p.vattr_components[i] = (i % 4 + 1) as u8;
            self.cs.sizes[i] = if n & 128 != 0 { (i % 5) as u8 } else { 0 };
            self.vs.sizes[i] = 4 - (i % 4) as u8;
        }
    }

    fn uniforms(&mut self, kinds: &[u32; 25], data: &[u32; 25], fs_count: u32, others: u32) {
        for base in [
            &mut self.cs.base,
            &mut self.vs.base,
            &mut self.gs.base,
            &mut self.gs_bin.base,
            &mut self.fs.base,
        ] {
            base.uniforms = UniformList {
                contents: kinds.as_ptr().cast_mut().cast(),
                data: data.as_ptr().cast_mut().cast(),
                count: others,
            };
        }
        self.fs.base.uniforms.count = fs_count;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Uniforms {
    Extended,
    Inline,
    MissingInline,
    MissingStorage,
    ZeroUnit,
    NoSpill,
    NoTexture,
    Unsupported,
}

impl Uniforms {
    fn textures(self) -> u32 {
        if matches!(self, Self::NoTexture | Self::Unsupported) {
            1
        } else {
            24
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Case {
    Packet(u32),
    Uniform(Uniforms),
    Reject(bool),
    Overflow,
}

impl Case {
    fn mode(self) -> u32 {
        if let Self::Packet(n) = self { n } else { 0 }
    }

    fn geometry(self) -> bool {
        matches!(self, Self::Uniform(_) | Self::Reject(true)) || self.mode() & 2 != 0
    }
}

struct Reference {
    bcl: List,
    indirect: List,
    bos: Vec<usize>,
    failed: bool,
    draws: u32,
    counted: bool,
    counting: bool,
    bounds: [u32; 4],
}

impl Reference {
    fn add(&mut self, index: usize) {
        // Two distinct pointers (30 and 31) share handle 32. Both BOs
        // with handle zero (32 and 33) retain their individual identity.
        if self.bos.contains(&index) || (index == 31 && self.bos.contains(&30)) {
            return;
        }
        if self.bos.len() == 64 {
            self.failed = true;
        } else {
            self.bos.push(index);
        }
    }

    fn encode(&mut self, case: Case) -> usize {
        let before = self.bos.len();
        if let Case::Reject(geometry) = case {
            self.failed = true;
            return if geometry { 5 } else { 3 };
        }
        if let Some(address) = self.records(case) {
            self.binning(case, address);
        }
        self.failed |= self.bcl.failed || self.indirect.failed;
        match case {
            Case::Packet(_) => self.bos.len() - before,
            // Five stages plus the textures, the three distinct used BOs
            // outside the initial pair, and any spill and inline UBO.
            Case::Uniform(variant) => {
                let spill = !matches!(
                    variant,
                    Uniforms::NoSpill | Uniforms::NoTexture | Uniforms::Unsupported
                );
                8 + variant.textures() as usize
                    + usize::from(spill)
                    + usize::from(variant == Uniforms::Inline)
            }
            // The 160-entry preflight deduplication table misses the final
            // duplicate but recognizes the shared handle of 30 and 31.
            Case::Overflow => 3 + 176 - 1,
            Case::Reject(_) => unreachable!(),
        }
    }
}

struct Recording {
    job: Job,
    bcl: [u8; 1024],
    indirect: [u8; 4096],
    reference: Reference,
}

impl Recording {
    fn start(bos: &[*mut Buffer; 210], inputs: &Inputs, bcl: usize, indirect: usize) -> Self {
        // SAFETY: Job consists of raw pointers, scalar fields and flags.
        // The two list mappings are installed at their final address below.
        let mut job: Job = unsafe { zeroed() };
        job.width = 1920;
        job.height = 1080;
        job.nrt = 8;
        job.msaa = inputs.pipeline.msaa;
        job.layers = if inputs.pipeline.has_gs { 4 } else { 1 };
        job.bcl_bo = bos[0];
        job.indirect_bo = bos[1];
        job.bos[..2].copy_from_slice(&bos[..2]);
        job.bo_count = 2;
        job.bcl.bo = bos[0];
        job.indirect.bo = bos[1];
        job.bcl.size = bcl as u32;
        job.indirect.size = indirect as u32;
        Self {
            job,
            bcl: [0xa5; 1024],
            indirect: [0xc7; 4096],
            reference: Reference {
                bcl: List::new(1024, bcl, 0xa5),
                indirect: List::new(4096, indirect, 0xc7),
                bos: vec![0, 1],
                failed: false,
                draws: 0,
                counting: false,
                counted: false,
                bounds: [0; 4],
            },
        }
    }

    /// # Safety
    /// The input owner retains all bound arrays and BOs through encoding.
    unsafe fn compare(
        &mut self,
        bos: &[*mut Buffer; 210],
        inputs: &mut Inputs,
        case: Case,
        ok: bool,
    ) {
        inputs.bind();
        let job = &mut self.job;
        job.dev = &mut inputs.dev;
        let job_ptr = ptr::from_mut(job);
        for (list, base) in [
            (&mut job.bcl, self.bcl.as_mut_ptr()),
            (&mut job.indirect, self.indirect.as_mut_ptr()),
        ] {
            let cursor = list.offset() as usize;
            list.job = job_ptr;
            list.base = base;
            list.next = base.wrapping_add(cursor);
        }
        let before = job.bo_count;
        let reference = &mut self.reference;
        let fresh = reference.encode(case);
        // SAFETY: The disjoint lists are stationary for these calls. All
        // live pointers address the local device, stage records or caller's
        // retained buffers and input tables. No GPU work is submitted.
        unsafe {
            assert_eq!(new_bos(job, &inputs.draw) as usize, fresh, "{case:?}");
            assert_eq!(encode(job, &inputs.draw), ok, "{case:?}");
        }
        assert_eq!(
            (job.failed, job.draw_count),
            (reference.failed, reference.draws),
            "{case:?}"
        );
        assert_eq!(
            (job.counted, job.counting),
            (reference.counted, reference.counting)
        );
        assert_eq!(
            [job.bb_x0, job.bb_y0, job.bb_x1, job.bb_y1],
            reference.bounds,
            "{case:?}"
        );
        if ok {
            assert_eq!(job.bo_count, before + fresh as u32);
        }
        assert_eq!(job.bo_count as usize, reference.bos.len(), "{case:?}");
        for (i, &index) in reference.bos.iter().enumerate() {
            assert_eq!(job.bos[i], bos[index], "BO {i} in {case:?}");
        }
        assert_eq!(job.bcl.offset() as usize, reference.bcl.offset);
        assert_eq!(job.indirect.offset() as usize, reference.indirect.offset);
        assert_eq!(self.bcl.as_slice(), reference.bcl.bytes, "BCL {case:?}");
        assert_eq!(
            self.indirect.as_slice(),
            reference.indirect.bytes,
            "indirect {case:?}"
        );
    }
}

fn packets(bos: &[*mut Buffer; 210]) {
    let targets = fixture::targets();
    for n in 0..512 {
        let mut inputs = Inputs::reset(bos);
        inputs.packet(n);
        inputs.draw = Draw::packet_input(n, bos, &targets);
        let mut out = Recording::start(bos, &inputs, 1024, 4096);
        // SAFETY: The live BO array and target table span both encodings.
        unsafe {
            out.compare(bos, &mut inputs, Case::Packet(n), true);
            inputs.draw.next_packet();
            out.compare(bos, &mut inputs, Case::Packet(n), true);
        }
    }
}

fn uniforms(bos: &[*mut Buffer; 210]) {
    let mut inputs = Inputs::reset(bos);
    let mut kinds = [
        0, 2, 3, 5, 4, 42, 43, 44, 45, 6, 7, 10, 11, 12, 13, 14, 15, 9, 26, 27, 35, 31, 32, 16, 19,
    ];
    let mut data = [0; 25];
    data[0] = 0x7fc0face;
    data[9] = 0x01000005;
    data[10] = 0x01000013;
    data[11] = 0x01000000;
    data[23] = 0x02001234;
    data[24] = 2;
    let mut ubos = [null_mut(), bos[30], bos[31]];
    let offsets = [0, 32, 48];
    let used = [bos[30], bos[31], bos[32], bos[33], bos[32], bos[1]];
    let surfaces: [Surface; 24] =
        core::array::from_fn(|i| uif_surface(bos[40 + i], 4096, 123 + i as u32, 100 + i as u32, 1));
    inputs.draw.bind_textures(&surfaces);
    inputs.draw.used = used.as_ptr();
    inputs.draw.used_count = 6;
    inputs.draw.ubos = ubos.as_ptr();
    inputs.draw.ubo_offsets = offsets.as_ptr();
    inputs.draw.ubo_count = 3;
    inputs.pipeline.has_gs = true;
    inputs.pipeline.gs_prim = 2;
    let check = |inputs: &mut Inputs, variant, bcl, indirect, ok| {
        let mut output = Recording::start(bos, inputs, bcl, indirect);
        // SAFETY: All BOs, surfaces, used/UBO tables and the two uniform
        // arrays belong to this frame and remain live during the call.
        unsafe { output.compare(bos, inputs, Case::Uniform(variant), ok) };
        (
            output.reference.bcl.offset,
            output.reference.indirect.offset,
        )
    };
    inputs.uniforms(&kinds, &data, 25, 25);
    check(&mut inputs, Uniforms::Extended, 1024, 4096, true);
    inputs.draw.ubo_count = 0;
    inputs.draw.ubo_bo[1] = bos[35];
    inputs.draw.ubo_offset[1] = 512;
    inputs.uniforms(&kinds, &data, 24, 24);
    let (bcl, mut indirect) = check(&mut inputs, Uniforms::Inline, 1024, 4096, true);
    assert_eq!((bcl, indirect), (100, 2100));
    for size in 0..bcl {
        (_, indirect) = check(&mut inputs, Uniforms::Inline, size, 4096, false);
    }
    for size in (0..indirect).step_by(3) {
        check(&mut inputs, Uniforms::Inline, 1024, size, false);
    }
    check(&mut inputs, Uniforms::Inline, 1024, indirect, true);
    inputs.draw.ubo_bo[1] = null_mut();
    check(&mut inputs, Uniforms::MissingInline, 1024, 4096, false);
    inputs.draw.ubo_count = 3;
    inputs.uniforms(&kinds, &data, 25, 24);
    ubos[2] = null_mut();
    inputs.draw.ubos = ubos.as_ptr();
    check(&mut inputs, Uniforms::MissingStorage, 1024, 4096, false);
    ubos[2] = bos[31];
    inputs.draw.ubos = ubos.as_ptr();
    data[23] = 0;
    inputs.uniforms(&kinds, &data, 25, 24);
    check(&mut inputs, Uniforms::ZeroUnit, 1024, 4096, false);
    data[23] = 0x02000000;
    inputs.uniforms(&kinds, &data, 25, 24);
    inputs.pipeline.spill_bo = null_mut();
    check(&mut inputs, Uniforms::NoSpill, 1024, 4096, false);
    inputs.draw.num_textures = 1;
    check(&mut inputs, Uniforms::NoTexture, 1024, 4096, false);
    kinds[3] = 1;
    inputs.uniforms(&kinds, &data, 25, 24);
    check(&mut inputs, Uniforms::Unsupported, 1024, 4096, false);
}

fn rejections(bos: &[*mut Buffer; 210]) {
    let mut inputs = Inputs::reset(bos);
    let mut out = Recording::start(bos, &inputs, 1024, 4096);
    inputs.pipeline.msaa = true;
    // SAFETY: The four deliberately incompatible pipelines retain their
    // stage records and BOs and have no optional bindings.
    unsafe {
        out.compare(bos, &mut inputs, Case::Reject(false), false);
        inputs = Inputs::reset(bos);
        inputs.pipeline.has_gs = true;
        inputs.pipeline.gs_prim = 1;
        Recording::start(bos, &inputs, 1024, 4096).compare(
            bos,
            &mut inputs,
            Case::Reject(true),
            false,
        );
        inputs.pipeline.gs_prim = 2;
        inputs.gs_bin.point = true;
        Recording::start(bos, &inputs, 1024, 4096).compare(
            bos,
            &mut inputs,
            Case::Reject(true),
            false,
        );
        inputs = Inputs::reset(bos);
        inputs.vs.point = true;
        Recording::start(bos, &inputs, 1024, 4096).compare(
            bos,
            &mut inputs,
            Case::Reject(false),
            false,
        );
    }
    let mut used: [*mut Buffer; 176] = core::array::from_fn(|i| bos[8 + i]);
    used[175] = used[174];
    inputs = Inputs::reset(bos);
    inputs.draw.used = used.as_ptr();
    inputs.draw.used_count = 176;
    let mut out = Recording::start(bos, &inputs, 1024, 4096);
    // SAFETY: The array covers all 176 entries. The final preflight accepts
    // absent program data and only inspects the existing job and BOs.
    unsafe {
        out.compare(bos, &mut inputs, Case::Overflow, false);
        inputs.bind();
        inputs.pipeline.fs.prog_data = null_mut();
        inputs.draw.pipeline = &raw const inputs.pipeline;
        // The 64-slot job already contains 59 of the 174 unique used BOs.
        assert_eq!(new_bos(&out.job, &inputs.draw), 115);
    }
}

#[test]
fn draw_packets_uniforms_and_partial_writes() {
    let mut buffers: [Buffer; 210] = core::array::from_fn(|i| Buffer {
        offset: (i as u32 + 1) * 65536,
        handle: i as u32 + 1,
        size: 65536,
        ..Buffer::default()
    });
    buffers[30].handle = buffers[31].handle;
    buffers[32].handle = 0;
    buffers[33].handle = 0;
    let bos = buffers.each_mut().map(ptr::from_mut);
    packets(&bos);
    uniforms(&bos);
    rejections(&bos);
}
