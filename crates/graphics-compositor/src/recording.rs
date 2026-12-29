//! Open and parked compositor recordings. Native storage moves as a unit,
//! but only one recording owns the receipts of the AIR passes it contains.
#![forbid(unsafe_code)]

use crate::batch::SyncHistory;
use crate::display::Target;
use crate::draw_plan::Progress;
use crate::order::Jobs;
use crate::picture::{self, Drawn};
use crate::runtime::{self, Failure};
use crate::storage::{Foreign, Snapshot};
use crate::submission::{Recovery, Slots};
use core::ptr::NonNull;

const MAX_PARTS: usize = 12;
pub const MAX_UPLOADS: usize = 32;
pub type Receipt = NonNull<u64>;

#[repr(C)]
pub struct Recording {
    pub(crate) progress: Progress,
    pub(crate) target: Target,
    pub(crate) active: bool,
    parts: u32,
    pub(crate) small: u32,
    pub(crate) large: u32,
    pub(crate) uploads: u32,
    pub(crate) hash: u64,
    pub(crate) before: u64,
    after: u64,
    receipts: [Option<Receipt>; MAX_PARTS],
}

impl Recording {
    // Beginning a job resets per-draw storage, not receipt ownership.
    // Only a transfer, submission or failure can retire the latter.
    pub fn begin(&mut self, target: Target, surface: u32, generation: u64) {
        self.active = true;
        self.hash = picture::start(surface, target.width, target.height);
        self.target = target;
        self.before = generation;
        self.after = 0;
        self.progress = Progress::default();
        self.small = 0;
        self.large = 0;
        self.uploads = 0;
    }

    pub fn wrote(&mut self, handle: u32, generation: u64) {
        if self.active && self.target.handle == handle {
            self.after = generation;
        }
    }

    pub fn stage(
        &mut self,
        table: &mut [Snapshot; MAX_UPLOADS],
        entry: Snapshot,
        bytes: u32,
        large: bool,
    ) {
        let used = if large {
            &mut self.large
        } else {
            &mut self.small
        };
        *used = used.wrapping_add(bytes);
        // Later uploads still consume ring space after snapshot storage fills.
        if let Some(slot) = table.get_mut(self.uploads as usize) {
            *slot = entry;
            self.uploads += 1;
        }
    }

    pub fn can_share(&self, target: &Target, held: bool, adding: bool) -> bool {
        !held && self.active && self.target == *target && (!adding || self.parts < MAX_PARTS as u32)
    }

    pub fn add(&mut self, receipt: Receipt, draws: u32) {
        self.receipts[self.parts as usize] = Some(receipt);
        self.parts += 1;
        self.progress.add_part(draws);
    }

    pub fn publish(&mut self, mut deliver: impl FnMut(Receipt)) {
        for slot in self.receipts.iter_mut().take(self.parts as usize) {
            if let Some(address) = slot.take() {
                // Publication may immediately release the pass and receipt.
                deliver(address);
            }
        }
        self.parts = 0;
    }

    // The native caller already copied the job into its other storage. The
    // abandoned copy cannot publish receipts, even if a later wait fails.
    pub fn transferred(&mut self, slots: &mut Slots, restoring: bool) {
        self.active = false;
        self.parts = 0;
        self.receipts.fill(None);
        *slots = if restoring {
            slots.restore()
        } else {
            slots.park()
        };
    }

    pub fn close(&mut self, cache_used: &mut bool) -> bool {
        self.active = false;
        core::mem::take(cache_used)
    }

    pub fn eligible(&self, clear: bool, failed: bool) -> bool {
        picture::eligible(
            self.hash,
            clear,
            self.parts,
            failed,
            self.before,
            self.after,
        )
    }

    // These are two distinct calls to the same native byte mixer used for
    // the draw inputs. Preserve all clear-color bits, including signed zero.
    pub fn remember(
        &self,
        history: &mut [Drawn; 256],
        color: &[f32; 4],
        mut mix: impl FnMut(u64, &[u32]) -> u64,
    ) -> bool {
        let hash = mix(self.hash, &self.target.picture_shape(self.progress.draws));
        let hash = mix(hash, &color.map(f32::to_bits));
        picture::record(history, self.target.handle, hash, self.before, self.after)
    }
}

// Successful submission releases shared passes before recording any CPU
// textures that were synchronized by this job. The same ordering applies
// to the synchronous backend, which does not publish a queue slot.
pub fn submitted(
    jobs: &mut impl Jobs,
    sources: &Foreign,
    synced: &mut SyncHistory,
    target: u32,
    deliver: impl FnMut(Receipt),
) {
    jobs.state().open.publish(deliver);
    if !jobs.off(c"synctrack") {
        sources.record(synced, target);
    }
}

// A lost submission invalidates the picture history. Only jobs containing
// linked passes lose their backing storage when the owners are notified.
pub fn lost(
    open: &mut Recording,
    parked: &mut Recording,
    slots: &mut Slots,
    history: &mut [Drawn; 256],
    mut fail: impl FnMut(Receipt),
) {
    history.fill(Drawn::default());
    if open.parts != 0 {
        open.publish(&mut fail);
        open.active = false;
    }
    if parked.parts != 0 {
        parked.publish(fail);
        parked.active = false;
        slots.parked = -1;
    }
}

// Release affected AIR passes and invalidate the picture cache before
// sampling the failure clock. Only a pause also invalidates a held clear.
pub fn failed(
    jobs: &mut impl Jobs,
    history: &mut [Drawn; 256],
    recovery: &mut Recovery,
    fail: impl FnMut(Receipt),
) -> Failure {
    let state = jobs.state();
    lost(
        state.open,
        state.parked,
        &mut state.queue.slots,
        history,
        fail,
    );
    let now = jobs.clock();
    runtime::failure(recovery, jobs.state().held, now)
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Recording>() == 192 && align_of::<Recording>() == 8);
    assert!(offset_of!(Recording, progress) == 0 && offset_of!(Recording, target) == 16);
    assert!(offset_of!(Recording, active) == 52 && offset_of!(Recording, parts) == 56);
    assert!(offset_of!(Recording, small) == 60 && offset_of!(Recording, large) == 64);
    assert!(offset_of!(Recording, uploads) == 68 && offset_of!(Recording, hash) == 72);
    assert!(offset_of!(Recording, before) == 80 && offset_of!(Recording, after) == 88);
    assert!(offset_of!(Recording, receipts) == 96);
};
