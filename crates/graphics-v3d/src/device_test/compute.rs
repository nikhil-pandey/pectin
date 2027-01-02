//! The 651 dispatches from Pectin's compute_parity.c. The expected register
//! values follow compute_reference.inc at 423e26b and Mesa 26.3.2's
//! v3dv_cmd_buffer.c and src/broadcom/common/v3d_csd.h.
//! Copyright © 2023 Raspberry Pi Ltd. SPDX-License-Identifier: MIT.
//! See third_party/licenses/mesa.txt.

use super::{Dispatch, dispatch_job, v3d_csd_choose_workgroups_per_supergroup};
use crate::abi::{Buffer, ComputeData, Device, DeviceInfo, SubmitCsd, UniformList};
use crate::device_ffi::release_buffer;
use crate::job::{texture::TextureBinding, uif_surface};
use crate::offline_ffi::{OFFLINE, Offline};
use crate::shader::ComputePipeline;
use core::mem::zeroed;
use core::ptr::{self, null, null_mut};
use std::{vec, vec::Vec};

#[path = "compute_packets.rs"]
mod packets;

// The first valid dispatch uses one invocation per group and 65,536
// concurrent slots. None of the subsequent groups needs a larger shared BO.
const SHARED_ADDRESS: u32 = 0x0010_2000;
const SHARED_SIZE: u32 = 65_536 * 144;

struct Scratch {
    bytes: Vec<u8>,
    handle: u32,
    address: u32,
    next_va: u32,
}

impl Scratch {
    fn begin(&mut self, words: usize) {
        let required = (4 * words).next_multiple_of(256) + 2048;
        if required > self.bytes.len() {
            self.bytes = vec![0; required.next_multiple_of(4096)];
            self.address = self.next_va;
            self.next_va += self.bytes.len() as u32 + 4096;
            // Shared memory occupies handle 2, after the first uniform page.
            if self.handle == 0 {
                self.handle = 1;
                self.next_va += SHARED_SIZE + 4096;
            } else {
                self.handle = (self.handle + 1).max(3);
            }
        }
        // Check that shrinking streams leave the remainder of the BO alone.
        self.bytes[..required].fill(0);
    }

    fn write(&mut self, words: &[u32]) {
        for (word, bytes) in words.iter().zip(self.bytes.as_chunks_mut::<4>().0) {
            bytes.copy_from_slice(&word.to_ne_bytes());
        }
    }

    fn submission(&self, info: &DeviceInfo, count: [u32; 3], size: u32, mode: u32) -> Expected {
        let groups = count.iter().product::<u32>();
        // SAFETY: Mesa reads the checked device record during this call.
        // The original comparison uses the same native scheduling helper.
        let per_supergroup = unsafe {
            v3d_csd_choose_workgroups_per_supergroup(
                info,
                mode & 2 != 0,
                mode & 8 != 0,
                if mode & 4 != 0 { 4 } else { 2 },
                groups,
                size,
            )
        };
        let batches = (per_supergroup * size).div_ceil(16);
        let full = groups / per_supergroup;
        let tail = groups - full * per_supergroup;
        let total = full * batches + (tail * size).div_ceil(16);
        let cfg = [
            count[0] << 16,
            count[1] << 16,
            count[2] << 16,
            0x03f0_0000 | ((batches - 1) << 12) | ((per_supergroup % 16) << 8) | (size % 256),
            total - (mode & 1), // Revision 5 encodes one fewer batch.
            0x409040 | ((mode >> 2) & 3),
            self.address,
        ];
        // Only the uniform BO is mapped. It is read once and never written.
        let bytes = self.bytes.len() as u64;
        Expected {
            cfg,
            handles: vec![9000, self.handle],
            pre: 1,
            post: 3,
            sync: [bytes, bytes],
        }
    }

    fn check(&self, gpu: &Offline, device: &Device) {
        if self.handle == 0 {
            assert_eq!(gpu.allocation_state(), (0, 0, self.next_va));
            assert!(device.csd_unif_bo.is_null() && device.csd_shared_bo.is_null());
            return;
        }
        assert_eq!(
            gpu.allocation_state(),
            (2, self.handle.max(2), self.next_va)
        );
        // SAFETY: The device retains its private buffers until replacement or
        // teardown. The queue is idle and the map is initialized on allocation.
        unsafe {
            let uniform = device.csd_unif_bo.as_ref().unwrap();
            assert_eq!(uniform.handle, self.handle);
            assert_eq!(uniform.offset, self.address);
            assert_eq!(uniform.size as usize, self.bytes.len());
            assert_eq!(&uniform.name[..9], b"csd_unif\0");
            assert!(!uniform.map.is_null());
            let actual = core::slice::from_raw_parts(uniform.map.cast::<u8>(), self.bytes.len());
            assert_eq!(actual, self.bytes);
            let shared = device.csd_shared_bo.as_ref().unwrap();
            assert_eq!(
                (shared.handle, shared.offset, shared.size),
                (2, SHARED_ADDRESS, SHARED_SIZE)
            );
            assert_eq!(&shared.name[..11], b"csd_shared\0");
            assert!(shared.map.is_null());
        }
    }
}

struct Expected {
    cfg: [u32; 7],
    handles: Vec<u32>,
    pre: u64,
    post: u64,
    sync: [u64; 2],
}

impl Expected {
    fn check(&self, actual: &SubmitCsd) {
        assert_eq!(actual.cfg, self.cfg);
        assert_eq!(actual.cfg7, 0);
        assert_eq!(actual.bo_handle_count as usize, self.handles.len());
        let mut handles = [0; 64];
        handles[..self.handles.len()].copy_from_slice(&self.handles);
        assert_eq!(actual.bo_handles, handles);
        assert_eq!(actual.bo_pre_nosync_mask, self.pre);
        assert_eq!(actual.bo_post_nosync_mask, self.post);
    }

    fn binding_masks(&mut self, mode: u32) {
        // UBO 0 aliases SSBO 0. Its unknown size gives way to the actual
        // resource. UBO 31 and SSBO 63 precede the other used buffers.
        for i in [0, 3, 4, 1, 2].into_iter().chain(5..62) {
            let bit = 1u64 << self.handles.len();
            self.handles.push(9120 + i);
            let writable = mode & 2 != 0 || (matches!(i, 0 | 4) && mode & 1 == 0);
            let skip_pre = i & 1 != 0 || (i & 4 != 0 && mode & 4 != 0);
            let skip_post = !writable || i & 3 != 0 || (i & 4 != 0 && mode & 8 != 0);
            if skip_pre {
                self.pre |= bit;
            }
            if skip_post {
                self.post |= bit;
            }
            if i & 12 != 0 {
                let size = u64::from(i + 1) * 4096;
                self.sync[usize::from(skip_pre)] += size;
                self.sync[usize::from(skip_post)] += size;
            }
        }
    }
}

fn dispatch(count: [u32; 3]) -> Dispatch {
    // SAFETY: The descriptor contains only scalar fields, flags and raw
    // pointers. Unbound slots and absent arrays have all-zero values.
    Dispatch {
        count,
        ..unsafe { zeroed() }
    }
}

fn uniforms(kinds: &[u32], data: &[u32]) -> UniformList {
    assert_eq!(kinds.len(), data.len());
    UniformList {
        contents: kinds.as_ptr().cast_mut().cast(),
        data: data.as_ptr().cast_mut().cast(),
        count: data.len() as u32,
    }
}

struct Script<'a> {
    gpu: &'a mut Offline,
    info: DeviceInfo,
    device: Device,
    code: Buffer,
    pipeline: ComputePipeline,
    program: ComputeData,
    scratch: Scratch,
    cases: usize,
    submitted: usize,
}

impl Script<'_> {
    /// # Safety
    /// Retain every bound array, texture, BO and program uniform through the
    /// synchronous dispatch. The offline queue records only value fields.
    unsafe fn compare(
        &mut self,
        input: Option<&mut Dispatch>,
        ok: bool,
        expected: Option<Expected>,
    ) {
        self.device.backend = ptr::from_mut(self.gpu).cast();
        self.device.devinfo = &raw mut self.info;
        self.pipeline.cs.bo = &raw mut self.code;
        self.pipeline.cs.prog_data = (&raw mut self.program).cast();
        let raw = input.map_or(null(), |request| {
            request.pipeline = &self.pipeline;
            ptr::from_ref(request)
        });
        // SAFETY: All borrowed fields are live by contract. This script
        // exclusively owns the queue, the device and both scratch slots.
        let result = unsafe { dispatch_job(&mut self.device, raw) };
        assert_eq!(result, ok, "dispatch {}", self.cases);
        let sync = expected.as_ref().map_or([0, 0], |s| s.sync);
        assert_eq!(self.gpu.take_sync_bytes(), sync, "dispatch {}", self.cases);
        self.scratch.check(self.gpu, &self.device);
        let log = self.gpu.compute_log();
        if let Some(expected) = expected {
            // SAFETY: The offline queue publishes the count only after
            // copying a complete SubmitCsd initialized by the Rust encoder.
            let actual = unsafe { log[self.submitted].assume_init_ref() };
            expected.check(actual);
            self.submitted += 1;
        }
        assert_eq!(log.len(), self.submitted);
        self.cases += 1;
    }

    fn groups(&mut self) {
        let mut input = dispatch([19, 3, 2]);
        input.base = [17, 12, 23];
        input.all[1] = 71;
        let kinds = [0, 28, 28, 28, 28, 29, 29, 29, 29, 33, 31, 32];
        let data = [0xaabbccdd, 0, 1, 2, 3, 0, 1, 2, 3, 0, 0, 0];
        self.program.base.uniforms = uniforms(&kinds, &data);
        self.program.shared_size = 144;
        let mut spill = Buffer {
            offset: 0x900000,
            size: 8192,
            handle: 9001,
            ..Buffer::default()
        };
        self.pipeline.spill_bo = &mut spill;
        self.pipeline.spill_size_per_thread = 128;
        for size in [1, 2, 3, 13, 16, 17, 63, 64, 65, 127, 128, 129, 255, 256] {
            self.program.local_size = [size, 1, 1];
            for mode in 0..16 {
                self.info.revision = if mode & 1 != 0 { 5 } else { 6 };
                self.program.can_use_supergroups = u8::from(mode & 2 != 0);
                self.program.base.threads = if mode & 4 != 0 { 4 } else { 2 };
                self.program.base.single_seg = u8::from(mode & 8 != 0);
                self.program.base.has_control_barrier = u8::from(mode & 8 != 0);
                let x = if mode & 1 != 0 { 19 } else { 65535 };
                input.count[0] = x;
                self.scratch.begin(12);
                self.scratch.write(&[
                    0xaabbccdd,
                    x,
                    71,
                    2,
                    1,
                    17,
                    12,
                    23,
                    0,
                    SHARED_ADDRESS,
                    0x900000,
                    128,
                ]);
                let mut expected =
                    self.scratch
                        .submission(&self.info, [x, 3, 2], size.into(), mode);
                expected.handles.extend([2, 9001]);
                expected.pre = 5;
                expected.post = 15;
                // SAFETY: Both uniform arrays and the spill BO remain live.
                unsafe { self.compare(Some(&mut input), true, Some(expected)) };
            }
        }
        // SAFETY: The arrays and spill BO still live. A zero dispatch
        // returns before the invalid local size or uniforms are evaluated.
        unsafe {
            self.program.local_size[0] = 0;
            self.compare(Some(&mut input), false, None);
            input.count[0] = 0;
            self.compare(Some(&mut input), true, None);
            self.program.local_size[0] = 8;
            self.program.shared_size = 0;
            self.pipeline.spill_bo = null_mut();
            self.compare(Some(&mut input), true, None);
        }
    }

    fn textures(&mut self) {
        let mut image = Buffer {
            handle: 9012,
            size: 1024 * 1024,
            offset: 0xe2340000,
            client_mapped: true,
            ..Buffer::default()
        };
        let kinds = [6, 7, 10, 11, 12, 13, 14, 15, 9, 10, 14];
        let data = [
            0x0f00000b, 0x0300000a, 0, 0, 0, 0, 0, 0, 0, 0xff000000, 0xff000000,
        ];
        self.program.base.uniforms = uniforms(&kinds, &data);
        let mut input = dispatch([7, 1, 2]);
        input.num_textures = 16;
        for format in 0..=96 {
            let mut surface = uif_surface(&mut image, 0x80, 869, 517, format);
            for mode in 0..4 {
                surface.tiling = mode;
                surface.levels = if mode == 0 { 1 } else { 9 };
                input.textures =
                    core::array::from_fn(|i| TextureBinding::compute_input(&surface, i as u8));
                input.not_first = mode & 1 != 0;
                input.not_last = mode & 2 != 0;
                self.scratch.begin(11);
                self.scratch.write(&[
                    0x1004cb,
                    0x1001ea,
                    869,
                    517,
                    1,
                    1,
                    surface.levels,
                    1,
                    0,
                    1,
                    1,
                ]);
                for slot in 0..16 {
                    let start = 256 + 64 * slot;
                    packets::states(
                        (&mut self.scratch.bytes[start..start + 64])
                            .try_into()
                            .unwrap(),
                        format,
                        mode,
                        slot as u32,
                    );
                }
                let mut expected = self.scratch.submission(&self.info, [7, 1, 2], 8, 15);
                expected.handles.push(9012);
                expected.pre |= u64::from(mode & 1) << 2;
                expected.post = 7;
                expected.sync[(mode & 1) as usize] += 1024 * 1024;
                expected.sync[1] += 1024 * 1024;
                // SAFETY: The image, surface and arrays remain live for both calls.
                unsafe {
                    self.compare(Some(&mut input), true, Some(expected));
                    if format == 96 && mode == 3 {
                        // The first uniform still asks for texture 15.
                        input.num_textures = 1;
                        self.scratch.begin(11);
                        packets::states(
                            (&mut self.scratch.bytes[256..320]).try_into().unwrap(),
                            format,
                            mode,
                            0,
                        );
                        self.compare(Some(&mut input), false, None);
                    }
                }
            }
        }
    }

    fn bindings(&mut self) {
        let mut alias = Buffer {
            handle: 9120,
            size: u32::MAX,
            no_sync: true,
            ..Buffer::default()
        };
        let mut buffers: [Buffer; 64] = core::array::from_fn(|i| Buffer {
            handle: 9120 + i as u32,
            offset: 4096 * i as u32,
            size: (i as u32 + 1) * 4096,
            no_sync: i & 1 != 0,
            no_post_sync: i & 2 != 0,
            client_mapped: i & 4 != 0,
            ..Buffer::default()
        });
        let map = buffers.as_mut_ptr().cast();
        for (i, bo) in buffers.iter_mut().enumerate() {
            if i & 8 != 0 {
                bo.map = map; // The encoder checks presence only.
            }
        }
        let used = buffers.each_mut().map(ptr::from_mut);
        let mut input = dispatch([777, 2, 1]);
        input.used = used.as_ptr();
        input.used_count = 62;
        input.ubo_bo[0] = &mut alias;
        input.ubo_bo[31] = used[3];
        input.ubo_size[0] = 48;
        input.ubo_offset[31] = 128;
        input.ssbo_bo[0] = used[0];
        input.ssbo_bo[63] = used[4];
        input.ssbo_offset[0] = 512;
        input.ssbo_size[63] = 47;
        let mut kinds = [16, 16, 21, 21, 19, 19, 20, 20];
        let mut data = [0x01000004, 0x20000024, 1, 32, 0, 63, 0, 63];
        self.program.base.uniforms = uniforms(&kinds, &data);
        for mode in 0..16 {
            input.ssbo_readonly_mask = if mode & 1 != 0 { u64::MAX } else { 0 };
            input.used_written = mode & 2 != 0;
            input.not_first = mode & 4 != 0;
            input.not_last = mode & 8 != 0;
            self.scratch.begin(8);
            self.scratch.write(&[
                4,
                3 * 4096 + 128 + 36,
                48,
                16384 - 128,
                512,
                16384,
                3584,
                47,
            ]);
            let mut expected = self.scratch.submission(&self.info, [777, 2, 1], 8, 15);
            expected.binding_masks(mode);
            // SAFETY: The BOs, binding pointers and both arrays outlive the call.
            unsafe { self.compare(Some(&mut input), true, Some(expected)) };
        }
        input.used_count += 1;
        // SAFETY: The full array covers the additional buffer. It exceeds
        // the submission limit only after the uniforms have been written.
        unsafe { self.compare(Some(&mut input), false, None) };
        input.used_count = 0;
        for invalid in [16, 21, 19, 20, 33, 31, 1] {
            kinds[0] = invalid;
            data[0] = 500;
            self.program.base.uniforms = uniforms(&kinds, &data);
            self.scratch.begin(8);
            // SAFETY: Invalid indices are encoded as data. The arrays and
            // all bound resources remain valid throughout rejection.
            unsafe { self.compare(Some(&mut input), false, None) };
        }
    }

    fn growth(&mut self) {
        let kinds = [0; 4097];
        let data: [u32; 4097] = core::array::from_fn(|i| 0xfade0000 | i as u32);
        let mut input = dispatch([1, 1, 1]);
        for n in [0, 1, 63, 64, 65, 512, 513, 4097, 64, 0] {
            self.program.base.uniforms = uniforms(&kinds[..n], &data[..n]);
            self.scratch.begin(n);
            self.scratch.write(&data[..n]);
            let expected = self.scratch.submission(&self.info, [1, 1, 1], 8, 15);
            // SAFETY: The local arrays hold all n constants until return.
            unsafe { self.compare(Some(&mut input), true, Some(expected)) };
        }
    }
}

pub(crate) fn run(gpu: &mut Offline) {
    // SAFETY: The checked Mesa records contain raw pointers, integer fields
    // and opaque bytes. The C workload starts with both records zeroed.
    let (mut info, program): (DeviceInfo, ComputeData) = unsafe { zeroed() };
    info.version = 71;
    info.revision = 6;
    info.qpu_count = 8;
    let mut script = Script {
        gpu,
        info,
        device: Device {
            devinfo: null_mut(),
            compiler: null(),
            ops: OFFLINE.table,
            backend: null_mut(),
            has_draw_index_record: false,
            shader_cache: null_mut(),
            csd_unif_bo: null_mut(),
            csd_shared_bo: null_mut(),
        },
        code: Buffer {
            handle: 9000,
            offset: 0x409000,
            size: 4096,
            no_sync: true,
            ..Buffer::default()
        },
        pipeline: ComputePipeline::default(),
        program,
        scratch: Scratch {
            bytes: Vec::new(),
            handle: 0,
            address: 0,
            next_va: 0x0010_0000,
        },
        cases: 0,
        submitted: 0,
    };
    script.pipeline.cs.code_offset = 64;
    // SAFETY: A null dispatch has no borrowed bindings.
    unsafe { script.compare(None, false, None) };
    script.groups();
    script.textures();
    script.bindings();
    script.growth();
    assert_eq!((script.cases, script.submitted), (651, 638));
    let uniform = script.device.csd_unif_bo;
    let shared = script.device.csd_shared_bo;
    script.device.backend = ptr::from_mut(script.gpu).cast();
    // SAFETY: Both scratch slots still belong to this offline device and
    // all synchronous submissions have completed. Release each exactly once.
    unsafe {
        release_buffer(&mut script.device, uniform);
        release_buffer(&mut script.device, shared);
    }
    assert_eq!(script.gpu.allocation_state().0, 0);
}
