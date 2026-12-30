//! Vertex and fragment intrinsics on one private render clone. Point
//! coordinates use the original load, so their rewrite starts after it.

use super::Scratch;
use crate::nir_ffi::{self, Kind, Open};
use crate::render::xr;
use crate::sampling_nir::{Alu, Def};
use core::ffi::{CStr, c_char, c_void};
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;

// Checked against Mesa in native/render_pass.h.
const SHADER_IN: u32 = 4;
const SHADER_OUT: u32 = 8;
const POINT_COORD: i32 = 25;
const COLOR_ZERO: i32 = 4;
const FLOAT: u8 = 2;

#[repr(C)]
struct Color<'a> {
    rgba: Def<'a>,
    write_mask: u32,
    components: u8,
    bits: u8,
    base: u8,
}

type Variable = NonNull<c_void>;

#[repr(C)]
struct Ops<'a> {
    intrinsic: unsafe extern "C" fn(Scratch) -> *const c_char,
    variable: unsafe extern "C" fn(Scratch, &mut u32) -> Option<Variable>,
    location: unsafe extern "C" fn(Variable) -> i32,
    point: unsafe extern "C" fn(Scratch, &mut u8) -> Def<'a>,
    target: unsafe extern "C" fn(Scratch, &mut u64) -> bool,
    component: unsafe extern "C" fn(Scratch) -> u32,
    color: unsafe extern "C" fn(Scratch, Variable, &mut MaybeUninit<Color<'a>>),
    before: unsafe extern "C" fn(Scratch, Scratch),
    after: unsafe extern "C" fn(Scratch, Scratch),
    replace: unsafe extern "C" fn(Scratch, Def<'a>),
    rewrite_after: unsafe extern "C" fn(Def<'a>, Def<'a>),
    tile: unsafe extern "C" fn(Scratch, Def<'a>),
    output: unsafe extern "C" fn(Scratch, i32) -> Option<Variable>,
    store: unsafe extern "C" fn(Scratch, Scratch, Variable, Def<'a>),
}

#[repr(C)]
struct Source<'a> {
    ops: &'a Ops<'a>,
    mask: u32,
}

#[repr(C)]
#[derive(Default)]
struct Xr {
    packed: Option<Variable>,
    mask: u32,
    invalid: bool,
}

const _: () = {
    assert!(size_of::<Color>() == 16 && align_of::<Color>() == 8);
    assert!(offset_of!(Color, rgba) == 0 && offset_of!(Color, write_mask) == 8);
    assert!(
        offset_of!(Color, components) == 12
            && offset_of!(Color, bits) == 13
            && offset_of!(Color, base) == 14
    );
    assert!(size_of::<Ops>() == 112 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, intrinsic) == 0 && offset_of!(Ops, variable) == 8);
    assert!(offset_of!(Ops, location) == 16 && offset_of!(Ops, point) == 24);
    assert!(offset_of!(Ops, target) == 32 && offset_of!(Ops, component) == 40);
    assert!(offset_of!(Ops, color) == 48 && offset_of!(Ops, before) == 56);
    assert!(offset_of!(Ops, after) == 64 && offset_of!(Ops, replace) == 72);
    assert!(offset_of!(Ops, rewrite_after) == 80 && offset_of!(Ops, tile) == 88);
    assert!(offset_of!(Ops, output) == 96 && offset_of!(Ops, store) == 104);
    assert!(size_of::<Source>() == 16 && align_of::<Source>() == 8);
    assert!(offset_of!(Source, ops) == 0 && offset_of!(Source, mask) == 8);
    assert!(size_of::<Xr>() == 16 && align_of::<Xr>() == 8);
    assert!(
        offset_of!(Xr, packed) == 0 && offset_of!(Xr, mask) == 8 && offset_of!(Xr, invalid) == 12
    );
};

impl<'a> Ops<'a> {
    /// # Safety
    /// Lend the current linked intrinsic, the matching builder and the
    /// state of this same traversal. Any existing output belongs to this
    /// private shader. Do not revisit an unlinked instruction.
    unsafe fn visit(&self, alu: Alu<'a>, instr: Scratch, kind: Kind, state: &mut Xr) -> bool {
        let b = alu.nir;
        // SAFETY: All reads refer to the current intrinsic and live operands.
        // Only a matching kind can emit or replace an instruction. The
        // builder is positioned afresh and no removed SSA value is reused.
        unsafe {
            // The Mesa intrinsic table supplies static NUL-terminated names.
            let name = CStr::from_ptr((self.intrinsic)(instr)).to_bytes();
            match (kind, name) {
                (Kind::Base, b"load_base_vertex") => {
                    (self.before)(b, instr);
                    (self.replace)(instr, alu.base_vertex());
                }
                (Kind::Point, b"load_deref") => {
                    let mut mode = 0;
                    let Some(var) = (self.variable)(instr, &mut mode) else {
                        return false;
                    };
                    if mode != SHADER_IN || (self.location)(var) != POINT_COORD {
                        return false;
                    }
                    let mut components = 0;
                    let coord = (self.point)(instr, &mut components);
                    if components != 2 {
                        return false;
                    }
                    (self.after)(b, instr);
                    (self.rewrite_after)(coord, alu.point_coord(coord));
                }
                (Kind::Xr, b"load_tlb_color_brcm") => {
                    let mut target = 0;
                    if !(self.target)(instr, &mut target) || target != 0 {
                        return false;
                    }
                    let component = (self.component)(instr);
                    (self.before)(b, instr);
                    (self.tile)(instr, alu.xr_load(component));
                }
                (Kind::Xr, b"store_deref") => {
                    let mut mode = 0;
                    let Some(var) = (self.variable)(instr, &mut mode) else {
                        return false;
                    };
                    if mode != SHADER_OUT || (self.location)(var) != COLOR_ZERO {
                        return false;
                    }
                    let mut color = MaybeUninit::uninit();
                    (self.color)(instr, var, &mut color);
                    let color = color.assume_init();
                    if !xr::valid_store(
                        color.base == FLOAT,
                        color.components,
                        color.bits,
                        color.write_mask,
                    ) {
                        state.invalid = true;
                        return false;
                    }
                    (self.before)(b, instr);
                    let output = *state
                        .packed
                        .get_or_insert_with(|| (self.output)(b, COLOR_ZERO).expect("XR output"));
                    (self.store)(b, instr, output, alu.xr_store(color.rgba, state.mask));
                }
                _ => return false,
            }
        }
        true
    }
}

/// # Safety
/// Select the matching private render clone with rp_open_pass. The job
/// owns the builder, graph and mask through completion. Return whether a
/// packed XR output was emitted, or failure after an invalid color store.
pub(super) unsafe fn run(open: Open, job: Scratch, kind: Kind) -> Result<bool, ()> {
    assert!(matches!(kind, Kind::Base | Kind::Point | Kind::Xr));
    // SAFETY: These three kinds supply the same immutable render source.
    let pass = unsafe { nir_ffi::begin(open, job, kind) };
    // SAFETY: The source is disjoint from cursor and shader storage.
    let source = unsafe { &*pass.context.cast::<Source<'_>>() };
    let mut state = Xr {
        mask: source.mask,
        ..Xr::default()
    };
    let alu = pass.alu;
    // SAFETY: Each visited intrinsic belongs to the selected shader. This
    // pass alone owns any output, including across function boundaries.
    unsafe { pass.run(|instr| source.ops.visit(alu, instr, kind, &mut state)) };
    if state.invalid {
        Err(())
    } else {
        Ok(state.packed.is_some())
    }
}

/// # Safety
/// The attributes fixture supplies one live intrinsic and the same native
/// table as production. XR state is exclusive and belongs to this shader.
// SAFETY: Sole comparison entry from native/render_pass.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_render_intrinsic<'a>(
    ops: &'a Ops<'a>,
    alu: Alu<'a>,
    instr: Scratch,
    kind: Kind,
    state: Option<&mut Xr>,
) -> bool {
    // SAFETY: The fixture's Mesa pass advances only upon return.
    unsafe { ops.visit(alu, instr, kind, state.unwrap_or(&mut Xr::default())) }
}
