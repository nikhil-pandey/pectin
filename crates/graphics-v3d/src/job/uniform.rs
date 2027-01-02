//! Mesa quniform_contents, checked against v3d_compiler.h in native/program_layout.h.

pub(crate) const CONSTANT: u32 = 0;
pub(crate) const VIEWPORT_X_SCALE: u32 = 2;
pub(crate) const VIEWPORT_Y_SCALE: u32 = 3;
pub(crate) const VIEWPORT_Z_OFFSET: u32 = 4;
pub(crate) const VIEWPORT_Z_SCALE: u32 = 5;
pub(crate) const TMU_CONFIG_P0: u32 = 6;
pub(crate) const TMU_CONFIG_P1: u32 = 7;
pub(crate) const TEXTURE_FIRST_LEVEL: u32 = 9;
pub(crate) const TEXTURE_WIDTH: u32 = 10;
pub(crate) const TEXTURE_HEIGHT: u32 = 11;
pub(crate) const TEXTURE_DEPTH: u32 = 12;
pub(crate) const TEXTURE_ARRAY_SIZE: u32 = 13;
pub(crate) const TEXTURE_LEVELS: u32 = 14;
pub(crate) const TEXTURE_SAMPLES: u32 = 15;
pub(crate) const UBO_ADDR: u32 = 16;
pub(crate) const SSBO_OFFSET: u32 = 19;
pub(crate) const LINE_WIDTH: u32 = 26;
pub(crate) const AA_LINE_WIDTH: u32 = 27;
pub(crate) const SPILL_OFFSET: u32 = 31;
pub(crate) const SPILL_SIZE_PER_THREAD: u32 = 32;
pub(crate) const FB_LAYERS: u32 = 35;
pub(crate) const BLEND_CONSTANT_R: u32 = 42;
pub(crate) const BLEND_CONSTANT_A: u32 = 45;
