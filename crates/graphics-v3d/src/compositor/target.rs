//! Shader compiler selection shared by the compositor and its cache workload.
#![forbid(unsafe_code)]

#[repr(u8)]
pub enum PipelineTarget {
    Color = 0,
    Blend = 1,
    Xr10 = 2,
    Xr10TwoPlane = 3,
    OnePass = 4,
}
