//! Read individual mfws_surface fields only when their consuming operation
//! has selected the corresponding storage. Retain no reference to the record.

use super::Source;
use crate::display::{Displays, Pair, Scanout, Target};
use crate::pool;
use crate::storage::Client;
use crate::validation::Surface;

#[cfg(test)]
#[path = "../scanout/tests.rs"]
mod scanout_tests;
#[cfg(test)]
#[path = "../display/tests.rs"]
mod tests;

/// # Safety
/// Under g_lock, lend the table exclusively and supply live display
/// descriptors with active storage fields. Only an accepted pair needs
/// complete layouts. Keep the BO live until removal or replacement.
pub(crate) unsafe fn attach_scanout(table: &mut Displays, src: *const Source, bgra: *const Source) {
    // SAFETY: Only the BGRA surface needs storage bounds for validation.
    let (source, display) = unsafe { (Source::display_fields(src), Source::display_storage(bgra)) };
    table.attach(source, display, || {
        // SAFETY: Both complete layouts are available after validation.
        unsafe {
            Pair {
                source: Source::target(src),
                scanout: Source::scanout(bgra),
            }
        }
    });
}

impl Source {
    /// # Safety
    /// The live display descriptor lends handle, dimensions and format.
    pub(crate) unsafe fn display_fields(dst: *const Self) -> Surface {
        // SAFETY: No client storage is needed to validate these fields.
        unsafe {
            Surface {
                handle: (*dst).reference.handle,
                width: (*dst).width,
                height: (*dst).height,
                fmt: (*dst).fmt,
                ..Surface::default()
            }
        }
    }

    /// # Safety
    /// Supply display fields and, for a nonzero handle, the GPU storage bounds.
    pub(crate) unsafe fn display_storage(dst: *const Self) -> Surface {
        // SAFETY: As in display_storage, ignore storage on CPU-only inputs.
        unsafe {
            let mut fields = Self::display_fields(dst);
            if fields.handle != 0 {
                fields.offset = (*dst).offset;
                fields.pitch = (*dst).pitch;
                fields.len = (*dst).len;
                fields.bpp = (*dst).bpp;
            }
            fields
        }
    }

    /// # Safety
    /// In addition to display storage, a GPU clear requires the BO address.
    pub(super) unsafe fn clear_fields(dst: *const Self) -> Surface {
        // SAFETY: Only read the VA on the original nonzero handle path.
        unsafe {
            let mut fields = Self::display_storage(dst);
            if fields.handle != 0 {
                fields.va = (*dst).va;
            }
            fields
        }
    }

    /// # Safety
    /// Supply a validated render target. Both plane layout fields must be
    /// initialized, even for a single plane, as required by target_key.
    pub(crate) unsafe fn target(dst: *const Self) -> Target {
        // SAFETY: Only the target identity fields are inspected.
        unsafe {
            Target {
                handle: (*dst).reference.handle,
                va: (*dst).va,
                offset: (*dst).offset,
                width: (*dst).width,
                height: (*dst).height,
                pitch: (*dst).pitch,
                format: (*dst).fmt,
                alpha_offset: (*dst).alpha_offset,
                alpha_pitch: (*dst).alpha_pitch,
            }
        }
    }

    /// # Safety
    /// Supply a live pooled destination with initialized identity fields.
    pub(crate) unsafe fn pool_source(dst: *const Self) -> pool::Source {
        // SAFETY: Held-clear identity is checked against the locked pool
        // separately, after copying these two fields.
        unsafe {
            pool::Source {
                generation: (*dst).generation,
                surface: (*dst).reference.surface_id,
                same_clear: false,
            }
        }
    }

    /// # Safety
    /// Supply a live renderable BO with size, address and synchronization flags.
    pub(crate) unsafe fn target_storage(dst: *const Self) -> Client {
        // SAFETY: The native destination wrapper omits generation and surface
        // ID. They are tracked separately when opening a pooled recording.
        unsafe {
            Client {
                handle: (*dst).reference.handle,
                va: (*dst).va,
                size: (*dst).len,
                clean: (*dst).clean != 0,
                no_post_sync: (*dst).no_post_sync != 0,
                ..Client::default()
            }
        }
    }

    /// # Safety
    /// Supply a validated display with live target storage and raster layout.
    pub(crate) unsafe fn scanout(dst: *const Self) -> Scanout {
        // SAFETY: A scanout uses only the first plane.
        unsafe {
            Scanout {
                client: Self::target_storage(dst),
                offset: (*dst).offset,
                width: (*dst).width,
                height: (*dst).height,
                pitch: (*dst).pitch,
            }
        }
    }
}
