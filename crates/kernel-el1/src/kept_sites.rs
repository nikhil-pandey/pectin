//! FlagM table indexing from kernel/translation/kept_sites.h at 3d268fa.
//! See ACKNOWLEDGMENTS.md and third_party/licenses/cam396.txt.

// root_search.cpp allocates the table. fast_path.S uses the same shifts
// and mask, then compares the full physical address to reject collisions.
pub fn kept_slot(physical: u64) -> usize {
    const KEPT_SITES: usize = 16384;
    ((physical >> 2) ^ (physical >> 16)) as usize & (KEPT_SITES - 1)
}
