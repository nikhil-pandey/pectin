//! Mesa builders for OpenCL queries.

use super::{Builder, Def};

inline! {
    local_invocation_id => load_local_invocation_id() -> Def;
    num_workgroups => load_num_workgroups() -> Def;
    invocation_id => load_global_invocation_id(bits: u32) -> Def where assert_eq!(bits, 32);
    dimension_value => vector_extract(vector: Def<'a>, index: Def<'a>) -> Def;
}

impl<'a> Builder<'a> {
    pub(crate) fn global_invocation_id(self) -> Def<'a> {
        self.invocation_id(32)
    }

    pub(crate) fn opencl_component(
        self,
        vector: Def<'a>,
        dimension: Def<'a>,
        size: bool,
    ) -> Def<'a> {
        assert!(vector.components() == 3 && vector.bits() == 32);
        let valid = self.ult_imm(dimension, 3);
        // Clamp before extracting even when the final selection ignores it.
        let component = self.dimension_value(vector, self.umin(dimension, self.imm_int(2)));
        self.bcsel(valid, component, self.imm_int(i32::from(size)))
    }

    pub(crate) fn load_ubo32(
        self,
        width: u32,
        slot: Def<'a>,
        offset: Def<'a>,
        alignment: u32,
    ) -> Def<'a> {
        assert!(
            matches!(width, 1 | 3)
                && matches!(alignment, 4 | 16)
                && slot.components() == 1
                && slot.bits() == 32
                && offset.components() == 1
                && offset.bits() == 32
        );
        self.load_ubo(slot, offset, width, 32, alignment)
    }
}
