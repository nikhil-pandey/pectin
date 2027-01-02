//! Original workgroup-barrier and divergent-loop walks from
//! barrier_reference.inc and uneven_reference.inc at 05e619e8.
use crate::coarsen_ffi::{Fields, Flow, Graph, Site, nodes};
use core::ffi::c_void;

// SAFETY: These are Mesa's inline helpers for the last block of each branch.
unsafe extern "C" {
    safe static pectin_sample_inline_if_last_then_block:
        unsafe extern "C" fn(Flow<'_>) -> *mut c_void;
    safe static pectin_sample_inline_if_last_else_block:
        unsafe extern "C" fn(Flow<'_>) -> *mut c_void;
    safe static pectin_sample_inline_block_ends_in_jump: unsafe extern "C" fn(*mut c_void) -> bool;
}

impl Fields {
    pub(in crate::coarsen_ffi) fn intrinsic(&self) -> &'static [u8] {
        if self.ty == 4 { self.name } else { &[] }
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
        // SAFETY: The attached parent or entry point lends a live list for the entire walk.
        unsafe { nodes::sites(self.ctx, parent, alternate) }.collect()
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
                            pectin_sample_inline_block_ends_in_jump(
                                pectin_sample_inline_if_last_then_block(branch),
                            ) || pectin_sample_inline_block_ends_in_jump(
                                pectin_sample_inline_if_last_else_block(branch),
                            )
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
