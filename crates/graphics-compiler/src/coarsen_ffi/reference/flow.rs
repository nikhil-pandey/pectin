//! Original workgroup-barrier and divergent-loop walks from
//! barrier_reference.inc and uneven_reference.inc at 05e619e8.
use crate::coarsen_ffi::{Cursor, Fields, Flow, Graph, Site};
use core::ffi::CStr;
use core::mem::MaybeUninit;

// SAFETY: The fixture reads the actual last block of one Mesa branch.
unsafe extern "C" {
    fn pectin_fixture_arm_jumps(branch: Flow<'_>, alternate: bool) -> bool;
}

impl Fields {
    pub(in crate::coarsen_ffi) fn intrinsic(&self) -> &'static [u8] {
        if self.ty != 4 || self.name.is_null() {
            return &[];
        }
        // SAFETY: Mesa's intrinsic table owns these static NUL-terminated
        // names. The native cursor copies them only for intrinsic nodes.
        unsafe { CStr::from_ptr(self.name) }.to_bytes()
    }

    pub(in crate::coarsen_ffi) fn parallel_flush(&self) -> bool {
        self.intrinsic() == b"image_store" && self.dimension == 9 && self.coherent
    }

    pub(in crate::coarsen_ffi) fn collective(&self) -> bool {
        (self.intrinsic() == b"barrier" && self.scope != 0) || self.parallel_flush()
    }
}

#[derive(Default)]
pub(in crate::coarsen_ffi) struct Barriers {
    pub in_loop: bool,
    pub bad_jump: bool,
}

impl<'a> Graph<'a> {
    // Collect unclassified instructions and control nodes. Each cursor
    // expires before recursion or an edit can invalidate its current block.
    pub(in crate::coarsen_ffi) fn sites(
        &self,
        parent: Option<Flow<'a>>,
        alternate: bool,
    ) -> Vec<(Site<'a>, Fields)> {
        let mut cursor = Cursor::default();
        let mut site = MaybeUninit::uninit();
        let mut fields = MaybeUninit::uninit();
        let mut result = Vec::new();
        // SAFETY: The attached parent or entry point lends a live list
        // for the whole walk. Each advance initializes both output records.
        unsafe {
            while (self.read.0.next_site)(
                self.ctx,
                parent,
                alternate,
                &mut cursor,
                &mut site,
                &mut fields,
            ) {
                result.push((site.assume_init_read(), fields.assume_init_read()));
            }
        }
        result
    }

    pub(in crate::coarsen_ffi) fn barriers(
        &self,
        parent: Option<Flow<'a>>,
        alternate: bool,
        inside_loop: bool,
        result: &mut Barriers,
    ) -> bool {
        let mut found = false;
        for (site, fields) in self.sites(parent, alternate) {
            match site.flow() {
                None if fields.collective() => {
                    found = true;
                    result.in_loop |= inside_loop;
                }
                Some(branch) if fields.ty == 1 => {
                    let left = self.barriers(Some(branch), false, inside_loop, result);
                    let right = self.barriers(Some(branch), true, inside_loop, result);
                    if left || right {
                        found = true;
                        // SAFETY: This is an attached if node, and the two
                        // completed walks only inspected its instructions.
                        result.bad_jump |= unsafe {
                            pectin_fixture_arm_jumps(branch, false)
                                || pectin_fixture_arm_jumps(branch, true)
                        };
                    }
                }
                Some(node) if fields.ty == 2 => {
                    found |= self.barriers(Some(node), false, true, result);
                }
                _ => {}
            }
        }
        found
    }

    pub(in crate::coarsen_ffi) fn uneven(&self, parent: Option<Flow<'a>>, alternate: bool) -> bool {
        for (site, fields) in self.sites(parent, alternate) {
            let node = site.flow().expect("divergence cursor yields control nodes");
            match fields.ty {
                2 if fields.divergent || self.uneven(Some(node), false) => return true,
                1 if self.uneven(Some(node), false) || self.uneven(Some(node), true) => {
                    return true;
                }
                _ => {}
            }
        }
        false
    }
}
