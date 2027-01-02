//! Open the two metadata copies without writing to the disk. While the
//! native lock is held no caller can observe a partially loaded image set.

use super::{Image, Images, Io, MAGIC, MetaPage, Store, journal, key_name, log};
use core::ffi::CStr;

enum LoadError {
    Corrupt,
    Io,
}

impl Images {
    fn load(&mut self, io: &Io, page: &MetaPage, partial: bool) -> Result<(), LoadError> {
        for entry in page.entries.iter().take(page.image_count as usize) {
            let fields = entry.fields;
            let mut data = io.buffer(fields.length as usize).ok_or(LoadError::Io)?;
            let image = Image {
                fields,
                reserved: 0,
                data: data.ptr(),
            };
            if !data.read(image.first_page()) {
                return Err(LoadError::Io);
            }
            // SAFETY: The validated page specifies a whole number of pages
            // and the provider completed the entire read into the new allocation.
            if unsafe { data.crc() } != fields.data_crc {
                drop(data);
                if !partial {
                    return Err(LoadError::Corrupt);
                }
                let name = key_name(fields.key);
                // SAFETY: The report consumes a terminated key and a slot number.
                unsafe {
                    log(
                        c"[pectin:nv] WARNING: image '%s' (slot %u) is corrupt and was dropped\n",
                        &[name.as_ptr() as u64, fields.slot.into()],
                    )
                };
                continue;
            }
            let record = self.records.get_mut(self.count).ok_or(LoadError::Io)?;
            *record = image;
            data.retain();
            self.count += 1;
        }
        Ok(())
    }
}

impl Store {
    pub(super) fn open(&mut self, io: &Io, rebind: bool) -> Result<(), &'static CStr> {
        let mut buffer = io
            .buffer(size_of::<[MetaPage; 2]>())
            .ok_or(c"out of memory")?;
        let pages = buffer
            .pages()
            .ok_or(c"metadata read failed (store left untouched)")?;
        let mut valid = [false; 2];
        for ((page, valid), generation) in pages.iter().zip(&mut valid).zip(&mut self.generations) {
            *valid = journal::meta_valid(page, MAGIC, super::super::checksum);
            *generation = if *valid { page.generation } else { 0 };
        }
        let plan = journal::recovery(pages, self.generations, self.floor);
        self.floor = plan.floor;
        self.slots = plan.slots;
        for attempt in plan.attempts {
            let copy = usize::from(attempt.copy != 0);
            if !valid[copy] {
                continue;
            }
            let page = &pages[copy];
            if let Err(error) = self.images.load(io, page, attempt.partial) {
                self.images.clear(io);
                if let LoadError::Io = error {
                    return Err(c"data read failed (store left untouched)");
                }
                // SAFETY: The copy index and generation fill the two integer arguments.
                unsafe {
                    log(c"[pectin:nv] metadata copy %u (gen %llu) has a corrupt image, trying the other copy\n",
                    &[copy as u64, page.generation])
                };
                continue;
            }
            if attempt.discard_newer {
                self.generations[copy ^ 1] = 0;
            }
            if page.key_check != [0; 16] && page.key_check != self.marker {
                self.images.clear(io);
                if !rebind {
                    return Err(c"store belongs to a different board identity; boot once with pectin_nv_rebind=1 to re-bind it (its keys are lost either way)");
                }
                // SAFETY: The fixed diagnostic takes no arguments.
                unsafe {
                    log(c"[pectin:nv] identity changed and pectin_nv_rebind=1: the stored keys are dropped\n", &[])
                };
            }
            // SAFETY: The report consumes the generation, copy index and bounded image count.
            unsafe {
                log(
                    c"[pectin:nv] loaded gen %llu (copy %d): %u image(s)\n",
                    &[page.generation, copy as u64, self.images.count as u64],
                )
            };
            for image in self.images.fields() {
                let name = key_name(image.key);
                // SAFETY: The stack key remains live for this synchronous report.
                unsafe {
                    log(
                        c"[pectin:nv]   '%s' %u bytes slot %u updates %u\n",
                        &[
                            name.as_ptr() as u64,
                            image.length.into(),
                            image.slot.into(),
                            image.update_count.into(),
                        ],
                    )
                };
            }
            return Ok(());
        }
        // SAFETY: No format arguments.
        unsafe { log(c"[pectin:nv] empty store (first use)\n", &[]) };
        Ok(())
    }
}
