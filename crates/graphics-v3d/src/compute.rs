//! V3D 7.1 compute dispatch. Adapted from mfv3d_job.c, Mesa 26.3.2
//! v3dv_cmd_buffer.c (cmd_buffer_create_csd_job), nir_to_vir.c and
//! src/broadcom/common/v3d_csd.h. Copyright © 2023 Raspberry Pi Ltd.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.

#![forbid(unsafe_code)]

use crate::abi::{MAX_JOB_BOS, SubmitCsd};

pub(crate) const STATE_BYTES: u32 = 2048;
pub(crate) const MAX_TEXTURES: usize = 16;

pub(crate) enum Error {
    Invalid,
    UniformAllocation(u32),
    SharedAllocation(u32, u32),
    UniformSize(u32, u32),
    MissingUbo(u32),
    MissingUboSize(u32),
    MissingSsbo(u32),
    MissingSsboSize(u32),
    NoShared,
    NoSpill,
    Unsupported(u32, u32),
    TooManyBuffers,
    Submission(u32, u32, u32, u32),
}

// Only the metadata needed by this encoder crosses mfv3d_job_abi.c.
#[repr(C)]
pub(crate) struct Program {
    pub kinds: *const u32,
    pub data: *const u32,
    pub count: u32,
    pub shared_size: u32,
    pub local_size: [u16; 3],
    pub threads: u8,
    pub single_seg: bool,
    pub has_control_barrier: bool,
    pub can_use_supergroups: bool,
    pub exact_batches: bool,
}

pub(crate) struct Plan {
    pub groups: u32,
    pub group_size: u32,
    pub uniform_bytes: u32,
    pub shared_groups: u32,
    pub shared_bytes: u32,
}

impl Program {
    pub(crate) fn plan(&self, count: [u32; 3]) -> Result<Plan, Error> {
        let groups = count.into_iter().fold(1, u32::wrapping_mul);
        let group_size = self
            .local_size
            .map(u32::from)
            .into_iter()
            .fold(1, u32::wrapping_mul);
        if group_size == 0 {
            return Err(Error::Invalid);
        }
        // The shader masks wg_in_mem to 16 - local_bits. A single invocation
        // uses no local bits, otherwise the hardware reserves 6 to 8.
        let slots = match group_size {
            1 => 65536,
            2..=64 => 1024,
            65..=128 => 512,
            _ => 256,
        };
        let shared_groups = groups.min(slots);
        let shared_bytes = self
            .shared_size
            .wrapping_mul(shared_groups)
            .wrapping_add(4095)
            & !4095;
        let uniform_bytes = self.count.wrapping_mul(4).wrapping_add(255) & !255;
        if self.count > uniform_bytes / 4 || uniform_bytes.checked_add(STATE_BYTES).is_none() {
            return Err(Error::UniformSize(self.count, uniform_bytes));
        }
        Ok(Plan {
            groups,
            group_size,
            uniform_bytes,
            shared_groups,
            shared_bytes,
        })
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Resource {
    pub handle: u32,
    pub offset: u32,
    pub size: u32,
    pub mapped: bool,
    pub client_mapped: bool,
    pub no_sync: bool,
    pub no_post_sync: bool,
}

pub(crate) enum Binding {
    Ubo(usize),
    Ssbo(usize),
}

pub(crate) struct Slot {
    pub resource: Resource,
    pub offset: u32,
    pub size: u32,
    pub writable: bool,
}

impl Slot {
    fn length(&self) -> u32 {
        if self.size != 0 {
            self.size
        } else {
            self.resource.size.wrapping_sub(self.offset)
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Texture {
    pub texture: u32,
    pub sampler: u32,
    pub width: u32,
    pub height: u32,
    pub levels: u32,
}

pub(crate) struct Uniforms<'a> {
    pub textures: &'a [Texture],
    pub counts: [u32; 3],
    pub bases: [u32; 3],
    pub shared: Option<u32>,
    pub spill: Option<u32>,
    pub spill_per_thread: u32,
}

pub(crate) struct Job {
    pub submit: SubmitCsd,
    resources: [Resource; MAX_JOB_BOS],
}

// enum quniform_contents, checked against the pinned compiler in mfv3d_job_abi.c.
mod uniform {
    pub const CONSTANT: u32 = 0;
    pub const TMU_CONFIG_P0: u32 = 6;
    pub const TMU_CONFIG_P1: u32 = 7;
    pub const TEXTURE_FIRST_LEVEL: u32 = 9;
    pub const TEXTURE_WIDTH: u32 = 10;
    pub const TEXTURE_HEIGHT: u32 = 11;
    pub const TEXTURE_DEPTH: u32 = 12;
    pub const TEXTURE_ARRAY_SIZE: u32 = 13;
    pub const TEXTURE_LEVELS: u32 = 14;
    pub const TEXTURE_SAMPLES: u32 = 15;
    pub const UBO_ADDR: u32 = 16;
    pub const SSBO_OFFSET: u32 = 19;
    pub const GET_SSBO_SIZE: u32 = 20;
    pub const GET_UBO_SIZE: u32 = 21;
    pub const NUM_WORK_GROUPS: u32 = 28;
    pub const WORK_GROUP_BASE: u32 = 29;
    pub const SPILL_OFFSET: u32 = 31;
    pub const SPILL_SIZE_PER_THREAD: u32 = 32;
    pub const SHARED_OFFSET: u32 = 33;
}

impl Job {
    pub(crate) fn new() -> Self {
        Self {
            submit: SubmitCsd {
                cfg: [0; 7],
                cfg7: 0,
                bo_handles: [0; MAX_JOB_BOS],
                bo_handle_count: 0,
                bo_pre_nosync_mask: 0,
                bo_post_nosync_mask: 0,
            },
            resources: [Resource::default(); MAX_JOB_BOS],
        }
    }

    // BO aliases can require stronger synchronization or supply a more
    // precise byte count. Keep submission order and the largest known size.
    pub(crate) fn add(&mut self, bo: Resource, writable: bool) -> bool {
        let sub = &mut self.submit;
        let count = sub.bo_handle_count as usize;
        if let Some(index) = sub.bo_handles[..count].iter().position(|&h| h == bo.handle) {
            let bit = 1u64 << index;
            if !bo.no_sync {
                sub.bo_pre_nosync_mask &= !bit;
                if writable && !bo.no_post_sync {
                    sub.bo_post_nosync_mask &= !bit;
                }
            }
            let previous = &mut self.resources[index];
            if bo.size != u32::MAX && (previous.size == u32::MAX || bo.size > previous.size) {
                *previous = bo;
            }
            return true;
        }
        if count == MAX_JOB_BOS {
            return false;
        }
        sub.bo_handles[count] = bo.handle;
        sub.bo_handle_count += 1;
        self.resources[count] = bo;
        if bo.no_sync {
            sub.bo_pre_nosync_mask |= 1 << count;
        }
        if bo.no_sync || !writable || bo.no_post_sync {
            sub.bo_post_nosync_mask |= 1 << count;
        }
        true
    }

    pub(crate) fn uniform(
        &mut self,
        input: &Uniforms<'_>,
        kind: u32,
        data: u32,
        lookup: impl FnOnce(Binding) -> Option<Slot>,
    ) -> Result<u32, Error> {
        use uniform::*;
        let unit = data >> 24;
        let offset = data & 0x00ff_ffff;
        let texture = input.textures.get(unit as usize);
        Ok(match kind {
            CONSTANT => data,
            UBO_ADDR => {
                let index = unit.checked_sub(1).ok_or(Error::MissingUbo(0))?;
                let slot = lookup(Binding::Ubo(index as usize)).ok_or(Error::MissingUbo(index))?;
                self.add(slot.resource, false);
                slot.resource
                    .offset
                    .wrapping_add(slot.offset)
                    .wrapping_add(offset)
            }
            GET_UBO_SIZE => {
                let index = data.checked_sub(1).ok_or(Error::MissingUboSize(0))?;
                lookup(Binding::Ubo(index as usize))
                    .ok_or(Error::MissingUboSize(index))?
                    .length()
            }
            SSBO_OFFSET => {
                let slot = lookup(Binding::Ssbo(data as usize)).ok_or(Error::MissingSsbo(data))?;
                self.add(slot.resource, slot.writable);
                slot.resource.offset.wrapping_add(slot.offset)
            }
            GET_SSBO_SIZE => lookup(Binding::Ssbo(data as usize))
                .ok_or(Error::MissingSsboSize(data))?
                .length(),
            NUM_WORK_GROUPS => input.counts.get(data as usize).copied().unwrap_or(1),
            WORK_GROUP_BASE => input.bases.get(data as usize).copied().unwrap_or(0),
            SHARED_OFFSET => input.shared.ok_or(Error::NoShared)?,
            SPILL_OFFSET => input.spill.ok_or(Error::NoSpill)?,
            SPILL_SIZE_PER_THREAD => input.spill_per_thread,
            TMU_CONFIG_P0 => texture.ok_or(Error::Invalid)?.texture | offset,
            TMU_CONFIG_P1 => texture.ok_or(Error::Invalid)?.sampler | offset,
            TEXTURE_WIDTH => texture.map_or(1, |t| t.width),
            TEXTURE_HEIGHT => texture.map_or(1, |t| t.height),
            TEXTURE_DEPTH | TEXTURE_ARRAY_SIZE | TEXTURE_SAMPLES => 1,
            TEXTURE_LEVELS => texture.map_or(1, |t| t.levels.max(1)),
            TEXTURE_FIRST_LEVEL => 0,
            _ => return Err(Error::Unsupported(kind, data)),
        })
    }

    pub(crate) fn configure(
        &mut self,
        plan: &Plan,
        program: &Program,
        count: [u32; 3],
        groups_per_sg: u32,
        code: u32,
        uniforms: u32,
    ) {
        // Each batch runs 16 lanes. The final supergroup may be partial.
        let batches_per_sg = groups_per_sg.wrapping_mul(plan.group_size).div_ceil(16);
        let full = plan.groups / groups_per_sg;
        let remainder = plan.groups % groups_per_sg;
        let batches = batches_per_sg
            .wrapping_mul(full)
            .wrapping_add(remainder.wrapping_mul(plan.group_size).div_ceil(16));
        let cfg = &mut self.submit.cfg;
        cfg[..3].copy_from_slice(&count.map(|n| n << 16));
        // Preserve Pectin's maximum concurrent supergroup ID of 63.
        cfg[3] = (63 << 20)
            | (batches_per_sg.wrapping_sub(1) << 12)
            | ((groups_per_sg & 15) << 8)
            | (plan.group_size & 255);
        cfg[4] = if program.exact_batches {
            batches
        } else {
            batches.wrapping_sub(1)
        };
        cfg[5] = code | (u32::from(program.single_seg) << 1) | u32::from(program.threads == 4);
        cfg[6] = uniforms;
    }

    pub(crate) fn sync_bytes(&mut self, not_first: bool, not_last: bool) -> (u64, u64) {
        let sub = &mut self.submit;
        let mut synced = 0;
        let mut skipped = 0;
        for (i, bo) in self.resources[..sub.bo_handle_count as usize]
            .iter()
            .enumerate()
        {
            let bit = 1 << i;
            if bo.client_mapped {
                // Slices of one dispatch share cache maintenance at its ends.
                if not_first {
                    sub.bo_pre_nosync_mask |= bit;
                }
                if not_last {
                    sub.bo_post_nosync_mask |= bit;
                }
            }
            if (bo.mapped || bo.client_mapped) && bo.size != u32::MAX {
                for mask in [sub.bo_pre_nosync_mask, sub.bo_post_nosync_mask] {
                    if mask & bit == 0 {
                        synced += u64::from(bo.size);
                    } else {
                        skipped += u64::from(bo.size);
                    }
                }
            }
        }
        (synced, skipped)
    }
}
