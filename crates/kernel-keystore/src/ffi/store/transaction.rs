//! Stage changes against a shallow snapshot. Only replace the live set after
//! all required transfers and cache flushes complete.

use super::{
    BAD_ARGUMENT, Descriptor, Fields, IO_ERROR, Image, Images, Io, MAGIC, MetaPage, NO_MEMORY,
    NO_RESOURCES, NOT_FOUND, PAGE_SIZE, SLOT_PAGES, SUCCESS, Store, journal, key_name, log,
};
use core::mem::MaybeUninit;

const PERSISTENT: u32 = 1;
const VOLATILE: u32 = 2;

impl Store {
    fn commit(
        &mut self,
        io: &Io,
        mode: u32,
        next: &Images,
        data: Option<Image>,
    ) -> Result<(), u32> {
        if mode == VOLATILE {
            return Ok(());
        }
        if mode != PERSISTENT || self.failed {
            return Err(IO_ERROR);
        }
        if let Some(image) = data
            && !io.write_image(image)
        {
            self.failed = true;
            io.fail();
            // SAFETY: The log argument is one unsigned slot number.
            unsafe {
                log(c"[pectin:nv] ERROR: data write to slot %u failed; store is read-only for this boot\n", &[image.fields.slot.into()])
            };
            return Err(IO_ERROR);
        }
        let mut buffer = io.buffer(size_of::<MetaPage>()).ok_or(NO_MEMORY)?;
        let plan = journal::commit(next.fields(), self.generations, self.floor);
        let meta = buffer.metadata(&self.marker).ok_or(NO_MEMORY)?;
        journal::build_meta(
            meta,
            MAGIC,
            plan.generation,
            next.fields(),
            super::super::checksum,
        );
        let written = buffer.write_metadata(plan.target);
        drop(buffer);
        if !written {
            self.failed = true;
            io.fail();
            // SAFETY: The target index and generation match the two integer formats.
            unsafe {
                log(c"[pectin:nv] ERROR: metadata write (copy %u, gen %llu) failed; store is read-only for this boot\n",
                &[plan.target.into(), plan.generation])
            };
            return Err(IO_ERROR);
        }
        let target = usize::from(plan.target != 0);
        self.generations[target] = plan.generation;
        self.floor = plan.generation;
        self.slots[target] = plan.slots;
        Ok(())
    }

    pub(super) unsafe fn write(
        &mut self,
        io: &Io,
        mode: u32,
        key: u32,
        src: *const u8,
        descriptor: Descriptor,
        length: u32,
    ) -> u32 {
        let plan = journal::plan_write(
            self.images.fields(),
            key,
            length,
            self.slots[0] | self.slots[1],
        );
        match plan.status {
            journal::WriteStatus::BadLength => return BAD_ARGUMENT,
            journal::WriteStatus::TooLarge => {
                let name = key_name(key);
                // SAFETY: The key is terminated and live through the synchronous report.
                unsafe {
                    log(
                        c"[pectin:nv] eanWrite '%s' %u bytes exceeds the %u byte slot\n",
                        &[
                            name.as_ptr() as u64,
                            length.into(),
                            (SLOT_PAGES * PAGE_SIZE).into(),
                        ],
                    )
                };
                return NO_RESOURCES;
            }
            journal::WriteStatus::NoSpace => return NO_RESOURCES,
            journal::WriteStatus::Ready => {}
        }
        let mut temp = MaybeUninit::uninit();
        let next = io.snapshot(&self.images, &mut temp);
        let position = plan.position as usize;
        let Some(entry) = next.records.get_mut(position) else {
            return NO_RESOURCES;
        };
        let old = (position < next.count).then_some(*entry);
        let Some(mut data) = io.buffer(length as usize) else {
            return NO_MEMORY;
        };
        // SAFETY: The entry point borrowed a readable buffer or validated descriptor.
        if !unsafe { data.fill(src, descriptor) } {
            return BAD_ARGUMENT;
        }
        // SAFETY: The full source transfer initialized every byte.
        let data_crc = unsafe { data.crc() };
        let image = Image {
            fields: Fields {
                key,
                slot: plan.slot,
                length,
                update_count: plan.updates,
                data_crc,
            },
            reserved: 0,
            data: data.ptr(),
        };
        *entry = image;
        if old.is_none() {
            next.count += 1;
        }
        if let Err(rc) = self.commit(io, mode, next, Some(image)) {
            return rc;
        }
        data.retain();
        if let Some(image) = old {
            io.release_image(image);
        }
        io.publish(next, &mut self.images);
        SUCCESS
    }

    pub(super) fn swap(&mut self, io: &Io, mode: u32, a: u32, b: u32) -> u32 {
        let plan = journal::plan_swap(self.images.fields(), a, b);
        match plan.status {
            journal::SwapStatus::Unchanged => return SUCCESS,
            journal::SwapStatus::NotFound => return NOT_FOUND,
            journal::SwapStatus::Ready => {}
        }
        let mut temp = MaybeUninit::uninit();
        let next = io.snapshot(&self.images, &mut temp);
        for change in plan.changes {
            if let Some(entry) = next.records.get_mut(change.position as usize) {
                entry.fields.key = change.key;
            }
        }
        if let Err(rc) = self.commit(io, mode, next, None) {
            return rc;
        }
        io.publish(next, &mut self.images);
        SUCCESS
    }

    #[cfg(not(native_nvstore_host))]
    pub(super) fn erase(&mut self, io: &Io, mode: u32, key: u32) -> u32 {
        let plan = journal::plan_erase(self.images.fields(), key);
        if !plan.remove {
            return SUCCESS;
        }
        let mut temp = MaybeUninit::uninit();
        let next = io.snapshot(&self.images, &mut temp);
        let Some(&last) = next.records.get(plan.remaining as usize) else {
            return NOT_FOUND;
        };
        let Some(entry) = next.records.get_mut(plan.position as usize) else {
            return NOT_FOUND;
        };
        let old = core::mem::replace(entry, last);
        next.count = plan.remaining as usize;
        if let Err(rc) = self.commit(io, mode, next, None) {
            return rc;
        }
        io.release_image(old);
        io.publish(next, &mut self.images);
        SUCCESS
    }
}
