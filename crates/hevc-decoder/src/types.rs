//! Layouts shared with media/hevc/lib/hevcfe.h. The engine embeds Decoder and
//! reads its parameter sets, frame slots and sequence flags directly.

#![forbid(unsafe_code)]

use core::ffi::CStr;
use core::mem::{align_of, offset_of, size_of};

pub(crate) const MAX_SLOTS: usize = 32;
pub(crate) const MAX_REFS: usize = 16;
pub(crate) const MAX_ACTIVE: usize = 15;
pub(crate) const MAX_COLS: usize = 20;
pub(crate) const MAX_ROWS: usize = 22;
pub(crate) const MAX_SEGMENTS: u32 = 600;

pub(crate) const SLICE_B: u8 = 0;
pub(crate) const SLICE_P: u8 = 1;
pub(crate) const SLICE_I: u8 = 2;

#[derive(Clone, Copy, Eq, PartialEq)]
#[repr(u32)]
pub(crate) enum Status {
    Ok,
    Skipped,
    Argument,
    State,
    Syntax,
    NeedIrap,
    NoParameterSet,
    ParameterChange,
    Profile,
    Level,
    Chroma,
    BitDepth,
    Size,
    CtbSize,
    Extension,
    TilesAndWpp,
    TileCount,
    Partition,
    SegmentCount,
    SliceMismatch,
    MissingReference,
    NoMotion,
    NoSlot,
    FifoFull,
}

pub(crate) type DecodeResult<T = ()> = Result<T, Status>;

pub(crate) fn status_text(status: u32) -> &'static CStr {
    const TEXT: &[&CStr] = &[
        c"OK: accepted",
        c"SKIPPED: not decoded by rule: RASL after a random access point, other layer, or NAL without effect",
        c"E_ARGUMENT: caller error",
        c"E_STATE: call or NAL out of sequence",
        c"E_SYNTAX: truncated or malformed header, or value outside the standard",
        c"E_NEED_IRAP: waiting for a random access picture",
        c"E_NO_PARAMETER_SET: SPS or PPS not received",
        c"E_PARAMETER_CHANGE: SPS changed inside a coded video sequence",
        c"E_PROFILE: not Main, Main 10 or Main Still Picture",
        c"E_LEVEL: level above the configured limit",
        c"E_CHROMA: not 4:2:0",
        c"E_BIT_DEPTH: not 8/8 or 10/10 bit",
        c"E_SIZE: picture size outside the decoder range",
        c"E_CTB_SIZE: coding tree block smaller than 16",
        c"E_EXTENSION: range, 3D or screen content extension",
        c"E_TILES_AND_WPP: tiles together with wavefront",
        c"E_TILE_COUNT: more than 20x22 tiles",
        c"E_PARTITION: slice, tile or wavefront partition breaks the standard",
        c"E_SEGMENT_COUNT: more than 600 slice segments",
        c"E_SLICE_MISMATCH: slices of one picture disagree",
        c"E_MISSING_REFERENCE: a picture needed for prediction is absent",
        c"E_NO_MOTION: collocated picture has no stored motion vectors",
        c"E_NO_SLOT: no free frame slot: release one and send the NAL again",
        c"E_FIFO_FULL: command buffer too small",
        c"E_ADDRESS: buffer misaligned, out of range, too small or overlapping",
    ];
    TEXT.get(status as usize)
        .copied()
        .unwrap_or(c"unknown status")
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Config {
    pub slots: u32,
    pub max_level_idc: u32,
    pub drop_prior_on_cra: bool,
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
#[repr(C)]
pub(crate) struct Rps {
    pub negative: u8,
    pub positive: u8,
    pub used: u16,
    pub delta: [i32; 16],
}

#[derive(Clone, Copy, Eq, PartialEq)]
#[repr(C)]
pub(crate) struct Scaling {
    pub list4: [[u8; 16]; 6],
    pub list8: [[u8; 64]; 6],
    pub list16: [[u8; 64]; 6],
    pub list32: [[u8; 64]; 2],
    pub dc16: [u8; 6],
    pub dc32: [u8; 2],
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
#[repr(C)]
pub(crate) struct Vui {
    pub sar_width: u16,
    pub sar_height: u16,
    pub aspect_idc: u8,
    pub video_format: u8,
    pub full_range: u8,
    pub primaries: u8,
    pub transfer: u8,
    pub matrix: u8,
    pub chroma_loc_top: u8,
    pub chroma_loc_bottom: u8,
    pub field_seq: u8,
    pub has_timing: u8,
    pub tick: u32,
    pub time_scale: u32,
    pub window: [u32; 4],
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Vps {
    pub valid: u8,
    pub id: u8,
    pub max_layers: u8,
    pub max_sub_layers: u8,
    pub level_idc: u8,
    pub tick: u32,
    pub time_scale: u32,
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
#[repr(C)]
pub(crate) struct Sps {
    pub valid: u8,
    pub id: u8,
    pub vps_id: u8,
    pub max_sub_layers: u8,
    pub profile_idc: u8,
    pub high_tier: u8,
    pub level_idc: u8,
    pub chroma_idc: u8,
    pub depth_luma: u8,
    pub depth_chroma: u8,
    pub log2_poc_lsb: u8,
    pub max_dpb: u8,
    pub max_reorder: u8,
    pub max_latency_plus1: u32,
    pub log2_min_cb: u8,
    pub log2_ctb: u8,
    pub log2_min_tb: u8,
    pub log2_max_tb: u8,
    pub depth_inter: u8,
    pub depth_intra: u8,
    pub scaling_enabled: u8,
    pub amp: u8,
    pub sao: u8,
    pub pcm: u8,
    pub pcm_depth_luma: u8,
    pub pcm_depth_chroma: u8,
    pub log2_min_pcm: u8,
    pub log2_max_pcm: u8,
    pub pcm_filter_off: u8,
    pub long_term: u8,
    pub lt_count: u8,
    pub temporal_mvp: u8,
    pub strong_intra: u8,
    pub rps_count: u8,
    pub width: u16,
    pub height: u16,
    pub ctb_cols: u16,
    pub ctb_rows: u16,
    pub crop: [u32; 4],
    pub lt_lsb: [u16; 32],
    pub lt_used: u32,
    pub generation: u32,
    pub vui: Vui,
    pub scaling: Scaling,
    pub rps: ReferenceSets,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Pps {
    pub valid: u8,
    pub id: u8,
    pub sps_id: u8,
    pub dependent_slices: u8,
    pub output_flag: u8,
    pub extra_bits: u8,
    pub sign_hiding: u8,
    pub cabac_init: u8,
    pub refs0: u8,
    pub refs1: u8,
    pub constrained_intra: u8,
    pub transform_skip: u8,
    pub cu_qp_delta: u8,
    pub qp_delta_depth: u8,
    pub slice_chroma_qp: u8,
    pub weighted: u8,
    pub weighted_bi: u8,
    pub transquant_bypass: u8,
    pub tiles: u8,
    pub wavefront: u8,
    pub cols: u8,
    pub rows: u8,
    pub uniform: u8,
    pub across_tiles: u8,
    pub across_slices: u8,
    pub deblock_override: u8,
    pub deblock_off: u8,
    pub scaling_present: u8,
    pub lists_modification: u8,
    pub log2_merge: u8,
    pub header_extension: u8,
    pub init_qp: i8,
    pub cb_offset: i8,
    pub cr_offset: i8,
    pub beta: i8,
    pub tc: i8,
    pub col_width: [u16; MAX_COLS],
    pub row_height: [u16; MAX_ROWS],
    pub scaling: Scaling,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Weight {
    pub weight: [i16; 3],
    pub offset: [i16; 3],
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Slice {
    pub nal_type: u8,
    pub temporal_id: u8,
    pub first: u8,
    pub dependent: u8,
    pub kind: u8,
    pub output: u8,
    pub no_prior_output: u8,
    pub pps_id: u8,
    pub rps_from_sps: u8,
    pub rps_index: u8,
    pub lt_count: u8,
    pub temporal_mvp: u8,
    pub sao_luma: u8,
    pub sao_chroma: u8,
    pub refs: [u8; 2],
    pub modified: [u8; 2],
    pub list: [[u8; MAX_ACTIVE]; 2],
    pub entry: [[u8; MAX_ACTIVE]; 2],
    pub mvd_l1_zero: u8,
    pub cabac_init: u8,
    pub from_l0: u8,
    pub collocated: u8,
    pub max_merge: u8,
    pub denom_luma: u8,
    pub denom_chroma: u8,
    pub deblock_off: u8,
    pub across_slices: u8,
    pub beta: i8,
    pub tc: i8,
    pub cb_offset: i8,
    pub cr_offset: i8,
    pub qp: i8,
    pub lt_lsb: [u16; 16],
    pub lt_used: u16,
    pub lt_msb_present: u16,
    pub lt_cycle: [i64; 16],
    pub poc_lsb: u32,
    pub address: u32,
    pub entry_points: u32,
    pub data_offset: u32,
    pub data_bytes: u32,
    pub w: [[Weight; MAX_ACTIVE]; 2],
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Frame {
    pub used: u8,
    pub reference: u8,
    pub wanted: u8,
    pub held: u8,
    pub motion: u8,
    pub latency: u32,
    pub poc: i32,
    pub serial: u64,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Picture {
    pub serial: u64,
    pub poc: i32,
    pub slot: u8,
    pub shown: u8,
    pub irap: u8,
    pub write_motion: u8,
    pub has_collocated: u8,
    pub collocated: u8,
    pub ref_count: u8,
    pub ref_slot: [u8; MAX_REFS],
    pub ref_poc: [i32; MAX_REFS],
    pub ref_long: u32,
    pub segments: u32,
    pub commands: u32,
    pub config2: u32,
    pub width: u16,
    pub height: u16,
    pub ctb_rows: u16,
    pub depth: u8,
    pub log2_ctb: u8,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Output {
    pub serial: u64,
    pub poc: i32,
    pub slot: u8,
    pub crop: [u32; 4],
    pub width: u16,
    pub height: u16,
    pub depth: u8,
    pub vui: Vui,
}

#[repr(C)]
pub(crate) struct Decoder {
    pub config: Config,
    pub generation: u32,
    pub vps: [Vps; 16],
    pub sps: [Sps; 16],
    pub new_sps: Sps,
    pub pps: [Pps; 64],
    pub new_pps: Pps,
    pub need_irap: u8,
    pub sequence_start: u8,
    pub skip_rasl: u8,
    pub active_sps: u8,
    pub active_generation: u32,
    pub prev_lsb_poc_valid: u32,
    pub prev_tid0_poc: i32,
    pub serial: u64,
    pub queue: OutputQueue,
    pub assembly: Assembly,
}

#[repr(C)]
pub(crate) struct OutputQueue {
    pub dpb: [Frame; MAX_SLOTS],
    pub output: [Output; MAX_SLOTS],
    pub output_head: u32,
    pub output_count: u32,
}

#[repr(C)]
pub(crate) struct Assembly {
    pub busy: u8,
    pub mvp: u8,
    pub rps_negative: u8,
    pub has_col: u8,
    pub region_col: u8,
    pub region_row: u8,
    pub total_current: u8,
    pub saved_before: u8,
    pub saved_after: u8,
    pub saved_lt: u8,
    pub start_ts: u32,
    pub slice_start_ts: u32,
    pub slice_start_word: u32,
    pub region_x: u32,
    pub region_y: u32,
    pub slice_word: u32,
    pub region_qp: i32,
    pub fifo_count: u32,
    pub col_bd: [u16; MAX_COLS + 1],
    pub row_bd: [u16; MAX_ROWS + 1],
    pub picture: Picture,
    pub slice: Slice,
    pub first_slice: Slice,
    pub next: Slice,
    pub first_rps: Rps,
    pub next_rps: Rps,
}

// Rust's array Default only covers lengths up to 32.
impl Default for Scaling {
    fn default() -> Self {
        Self {
            list4: [[0; 16]; 6],
            list8: [[0; 64]; 6],
            list16: [[0; 64]; 6],
            list32: [[0; 64]; 2],
            dc16: [0; 6],
            dc32: [0; 2],
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
#[repr(transparent)]
pub(crate) struct ReferenceSets(pub [Rps; 65]);

impl Default for ReferenceSets {
    fn default() -> Self {
        Self([Rps::default(); 65])
    }
}

// Matched by tests/hevc/decoder_layout.c. In particular the two nested Rust
// structs must introduce no extra padding in the caller's flat hfe_decoder.
const _: () = {
    assert!(size_of::<Config>() == 12 && align_of::<Config>() == 4);
    assert!(offset_of!(Config, max_level_idc) == 4);
    assert!(offset_of!(Config, drop_prior_on_cra) == 8);
    assert!(size_of::<Rps>() == 68 && align_of::<Rps>() == 4);
    assert!(size_of::<Scaling>() == 1000 && align_of::<Scaling>() == 1);
    assert!(size_of::<Vui>() == 40 && align_of::<Vui>() == 4);
    assert!(size_of::<Vps>() == 16 && align_of::<Vps>() == 4);
    assert!(size_of::<Sps>() == 5596 && align_of::<Sps>() == 4);
    assert!(offset_of!(Sps, id) == 1);
    assert!(offset_of!(Sps, depth_luma) == 8);
    assert!(offset_of!(Sps, max_dpb) == 11);
    assert!(offset_of!(Sps, width) == 40);
    assert!(offset_of!(Sps, crop) == 48);
    assert!(offset_of!(Sps, vui) == 136);
    assert!(offset_of!(Sps, rps) == 1176);
    assert!(size_of::<Pps>() == 1120 && align_of::<Pps>() == 2);
    assert!(offset_of!(Pps, sps_id) == 2);
    assert!(offset_of!(Pps, scaling) == 120);
    assert!(size_of::<Weight>() == 12 && align_of::<Weight>() == 2);
    assert!(size_of::<Slice>() == 640 && align_of::<Slice>() == 8);
    assert!(offset_of!(Slice, kind) == 4);
    assert!(offset_of!(Slice, cabac_init) == 79);
    assert!(offset_of!(Slice, qp) == 91);
    assert!(offset_of!(Slice, w) == 276);
    assert!(size_of::<Frame>() == 24 && align_of::<Frame>() == 8);
    assert!(offset_of!(Frame, reference) == 1);
    assert!(offset_of!(Frame, poc) == 12);
    assert!(offset_of!(Frame, serial) == 16);
    assert!(size_of::<Picture>() == 128 && align_of::<Picture>() == 8);
    assert!(offset_of!(Picture, poc) == 8);
    assert!(offset_of!(Picture, slot) == 12);
    assert!(offset_of!(Picture, ref_slot) == 19);
    assert!(offset_of!(Picture, ref_poc) == 36);
    assert!(offset_of!(Picture, commands) == 108);
    assert!(offset_of!(Picture, config2) == 112);
    assert!(offset_of!(Picture, width) == 116);
    assert!(offset_of!(Picture, log2_ctb) == 123);
    assert!(size_of::<Output>() == 80 && align_of::<Output>() == 8);
    assert!(offset_of!(Output, slot) == 12);
    assert!(offset_of!(Output, crop) == 16);
    assert!(offset_of!(Output, vui) == 40);
    assert!(size_of::<Decoder>() == 173888 && align_of::<Decoder>() == 8);
    assert!(offset_of!(Decoder, sps) == 272);
    assert!(offset_of!(Decoder, pps) == 95404);
    assert!(offset_of!(Decoder, need_irap) == 168204);
    assert!(offset_of!(Decoder, sequence_start) == 168205);
    assert!(offset_of!(Decoder, queue.dpb) == 168232);
    assert!(offset_of!(Decoder, queue.output) == 169000);
    assert!(offset_of!(Decoder, assembly.busy) == 171568);
    assert!(offset_of!(Decoder, assembly.picture) == 171704);
    assert!(offset_of!(Decoder, assembly.next_rps) == 173820);
};
