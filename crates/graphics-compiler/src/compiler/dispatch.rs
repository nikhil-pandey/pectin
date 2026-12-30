//! Resource binding and submission for a locked Metal compute dispatch.
//! The native driver keeps the client descriptors, uploads and GPU objects.
use super::{
    BUFFERS, BufferAction, BufferBinding, Preparation, RunResult, Scratch, Submission, SubmitStep,
    Usage,
};
use crate::pass::params::COMPUTE_WORDS;
use crate::shadow::JobView;
use crate::texture::SLOTS;
use core::mem::offset_of;

const TEXTURE_BASE: u32 = 32;
const MAX_UNITS: usize = 16; // MF_CS_MAX_TEXTURES

// A declared slot can contain only setBytes data, a client allocation or
// neither. The descriptor reader projects only initialized fields.
#[repr(C)]
pub(crate) struct Buffer {
    pub(crate) bytes: u32,
    pub(crate) offset: u32,
    pub(crate) size: u32,
    pub(crate) client: bool,
}

const _: () = {
    assert!(size_of::<Buffer>() == 16 && align_of::<Buffer>() == 4);
    assert!(offset_of!(Buffer, bytes) == 0 && offset_of!(Buffer, offset) == 4);
    assert!(offset_of!(Buffer, size) == 8 && offset_of!(Buffer, client) == 12);
    assert!(BUFFERS == 31 && SLOTS == 16 && COMPUTE_WORDS == 1128);
};

#[repr(u8)]
pub(crate) enum Outcome {
    Failed,
    Complete,
    NoVariant,
}

pub(crate) struct Driver<'a, Resources> {
    pub prepare: &'a mut dyn FnMut(Preparation, u32, bool) -> bool,
    pub params: &'a dyn Fn(u32) -> (u32, Resources),
    pub buffer: &'a dyn Fn(&Resources, u32) -> Buffer,
    pub bind_buffer: &'a dyn Fn(&Resources, u32, BufferBinding),
    pub bind_storage: &'a dyn Fn(&Resources, u32),
    pub bind_used: &'a dyn Fn(&Resources) -> bool,
    pub bind_units: &'a dyn Fn(&Resources, u32, u32, &mut u32) -> bool,
    pub publish: &'a dyn Fn(&Resources, u64, u32) -> bool,
    pub run_box: &'a dyn Fn(u32) -> RunResult,
    pub finish: &'a dyn Fn(SubmitStep, u32, RunResult),
}

pub(crate) struct Dispatch {
    pub usage: Usage,
    pub buffers: u32,
    pub reads_addresses: bool,
    pub boxes: u32,
}

impl Dispatch {
    pub(crate) fn run<R>(self, pending: bool, queued: bool, driver: Driver<'_, R>) -> Outcome {
        if !self
            .usage
            .prepare(pending, queued, self.boxes, &mut *driver.prepare)
        {
            // No scratch modifications, copies or allocations before every
            // box has compiled. The caller reports allocation failure if
            // compilation did not already supply a diagnostic.
            return Outcome::NoVariant;
        }

        let storage = self.usage.tex_read_mask | self.usage.tex_write_mask;
        let used = storage | self.usage.tex_query_mask;
        // All variants for this dispatch have the same texture units.
        let (units, resources) = (driver.params)(used);
        let mut read_only = 0;
        let mut shadows = 0;
        let ready = self.bind_storage(&driver, &resources, storage, &mut read_only)
            && (!self.reads_addresses || (driver.bind_used)(&resources))
            && (driver.bind_units)(&resources, units, used, &mut shadows);
        let logging = (driver.publish)(&resources, read_only, if ready { units } else { 0 });

        // A failed binding can own a prefix of the texture copies or just
        // one of the two allocations for indirectly accessed buffers.
        let submission = Submission {
            ready,
            boxes: self.boxes,
            shadows,
            writes: self.usage.tex_write_mask,
            log_textures: logging.then_some(used),
        };
        if submission.finish(driver.run_box, driver.finish) {
            Outcome::Complete
        } else {
            Outcome::Failed
        }
    }

    fn bind_storage<R>(
        &self,
        driver: &Driver<'_, R>,
        resources: &R,
        storage: u32,
        read_only: &mut u64,
    ) -> bool {
        let mut scratch = Scratch {
            next: (COMPUTE_WORDS * size_of::<u32>()) as u32,
            zero: 0,
        };
        for index in 0..BUFFERS as u32 {
            let bit = 1 << index;
            if self.buffers & bit == 0 {
                continue;
            }
            let input = (driver.buffer)(resources, index);
            let binding = scratch.bind(
                input.bytes,
                input.client,
                input.offset,
                input.size,
                self.usage.buf_used_mask & bit != 0,
                self.usage.buf_write_mask & bit != 0,
            );
            let failed = matches!(
                binding.action,
                BufferAction::TooLarge | BufferAction::Unbound
            );
            if !failed && !matches!(binding.action, BufferAction::Client) {
                *read_only |= u64::from(bit);
            }
            (driver.bind_buffer)(resources, index, binding);
            if failed {
                return false;
            }
        }

        // A query-only texture contributes dimensions but no storage.
        for index in 0..SLOTS as u32 {
            let bit = 1 << index;
            if storage & bit != 0 {
                (driver.bind_storage)(resources, index);
                if self.usage.tex_write_mask & bit == 0 {
                    *read_only |= 1u64 << (TEXTURE_BASE + index);
                }
            }
        }
        true
    }
}

pub(crate) fn bind_units<T>(
    units: u32,
    shadows: &mut u32,
    select: impl Fn(u32) -> Option<(JobView, bool, T)>,
    bind: impl Fn(u32, u32, bool, u32, T) -> bool,
) -> bool {
    let mut copies = [JobView::default(); MAX_UNITS];
    if units > MAX_UNITS as u32 {
        return false;
    }
    for unit in 0..units {
        let Some((mut view, needs_mips, binding)) = select(unit) else {
            return false;
        };
        if view.handle == 0 {
            return false;
        }
        // Different sampling modes can share a base-only copy. Retain
        // level zero's native 0/1 spelling when passing the view back.
        if !needs_mips {
            view.levels = view.levels.min(1);
        }
        let slot = view.lookup(&copies[..*shadows as usize]);
        let acquire = slot == u32::MAX;
        let slot = if acquire { *shadows } else { slot };
        if !bind(unit, slot, acquire, view.levels, binding) {
            return false;
        }
        if acquire {
            copies[slot as usize] = view;
            *shadows += 1;
        }
    }
    true
}
