//! Linked TMU selection, emitted instructions and cache masks on unmodified shaders.
use super::super::{Lower, Ops, visit};
use super::{
    Alu, Builder, Def, Fixture, OfflineDevice, Ptr, pectin_texture_fixture_shader,
    pectin_texture_fixture_source, pectin_texture_fixture_tex,
    sample::pectin_texture_fixture_info,
    texel::{
        pectin_texture_fixture_before, pectin_texture_fixture_begin, pectin_texture_fixture_insert,
    },
};
use crate::texture::{
    INLINE, Key, SLOTS, access, format,
    tmu::{
        Fetches,
        workload::{self, Probe, Selection, State},
    },
};
use crate::tmu_ffi::{self, NextTexture};
use core::{cell::Cell, ffi::CStr, mem::MaybeUninit, ptr};

// SAFETY: The fixture returns the same immutable scan function that native
// render and compute stages supply with their live Mesa shader.
unsafe extern "C" {
    fn pectin_texture_fixture_next() -> NextTexture;
}

struct Input<'a> {
    probe: Probe,
    instr: Ptr,
    tex: Ptr,
    coord: Option<Def<'a>>,
    lod: Option<Def<'a>>,
    ms_index: Option<Def<'a>>,
}

impl<'a> Input<'a> {
    fn insert(b: Alu<'a>, p: Probe) -> Self {
        // SAFETY: The fixture allocates six source slots, enough for a
        // coordinate, two gradients, offset, minimum and comparison.
        let tex = unsafe {
            pectin_texture_fixture_tex(
                b.nir,
                p.op,
                p.dimension,
                p.array,
                p.shadow,
                p.slot,
                p.sampler,
                p.result,
                p.components,
                0,
                6,
            )
        };
        let mut count = 0;
        let mut add = |tag, def| {
            assert!(count < 6);
            count += 1;
            // SAFETY: The next source is unused and belongs to this shader.
            unsafe { pectin_texture_fixture_source(tex, tag, def) };
            def
        };
        let coord = (!matches!(p.op, 8 | 11)).then(|| add(0, b.undef(p.components)));
        let lod = matches!(p.op, 2 | 4 | 8)
            .then(|| add(5, if p.base { b.imm_int(0) } else { b.undef(1) }));
        if p.op == 1 {
            add(4, b.undef(1));
        }
        if p.op == 3 {
            add(11, b.undef(2));
            add(12, b.undef(2));
        }
        let ms_index = (p.op == 5).then(|| add(9, b.undef(1)));
        if p.offset {
            add(3, b.undef(2));
        }
        if p.minimum {
            add(6, b.undef(1));
        }
        if p.shadow {
            add(2, b.undef(1));
        }
        // SAFETY: All sources are initialized. Mesa links this texture and
        // one matching use into the fixture's only function.
        let instr = unsafe { pectin_texture_fixture_insert(b.nir, tex, p.channels()) };
        Self {
            probe: p,
            instr,
            tex,
            coord,
            lod,
            ms_index,
        }
    }

    fn bind(&self, b: Alu<'a>, selection: Selection, ops: &Ops<'a>, state: &mut State) {
        let components = self.probe.components;
        let xy = (selection.rect && components > 2).then(|| b.trim(self.coord.unwrap(), 2));
        let zero = selection.zero.then(|| b.imm_float(0.));
        // SAFETY: The selected linked texture belongs to the current
        // shader. Only SSA definitions survive the native source insertion.
        let mut lod = unsafe {
            (ops.bind)(
                b.nir,
                self.tex,
                selection.index,
                selection.rect,
                xy,
                zero,
                selection.quantize,
            )
        };
        if selection.quantize {
            let value = selection.quantized(b, lod.unwrap());
            // SAFETY: The explicit level is present on this linked texture.
            unsafe { (ops.rewrite)(self.tex, true, value) };
            lod = Some(value);
        }
        if !selection.round || components < 2 {
            return;
        }
        let components = if selection.rect { 2 } else { components };
        if components > 4 {
            state.fail("unsupported texture vector shape");
            return;
        }
        let size = (!selection.rect).then(|| {
            // SAFETY: Query the combined unit before rewriting its coordinate.
            unsafe { (ops.size)(b.nir, self.tex) }.expect("TMU base size")
        });
        let coord = selection.rounded(b, xy.or(self.coord).unwrap(), components, size, lod);
        // SAFETY: The original linked instruction has a coordinate source.
        unsafe { (ops.rewrite)(self.tex, false, coord) };
    }

    fn sample(&self, b: Builder<'a>, key: Key, ops: &Ops<'a>) -> Def<'a> {
        // SAFETY: The fixture still owns the linked instruction. All its
        // source definitions remain live until the subsequent replacement.
        let info = unsafe { pectin_texture_fixture_info(self.tex) };
        info.lower(b, key, self.coord.unwrap(), |comparison, level, bias| {
            // SAFETY: Use the instruction's own shader and intact operands.
            unsafe { (ops.sample)(b.nir, self.tex, comparison, level, bias) }
        })
    }

    fn reference(
        &self,
        b: Builder<'a>,
        keys: &[Key],
        capacity: u32,
        ops: &Ops<'a>,
        state: &mut State,
    ) -> bool {
        let p = self.probe;
        let slot = p.slot;
        let format = b.bound_format();
        // SAFETY: This instruction was just returned by the current cursor.
        unsafe { pectin_texture_fixture_before(b.nir, self.instr) };
        if let Some(selection) = format.and_then(|f| p.select(state, f, keys, capacity)) {
            self.bind(b.alu, selection, ops, state);
            return true;
        }
        let sampler = p.sampler;
        let missing = || format!("sampler {sampler}: no sampler bound");
        let dim = if p.dimension <= 3 {
            (p.dimension + 1) as u8
        } else {
            0
        };
        let (result, resize) = match p.op {
            8 => (
                Some(b.dimensions(self.lod, dim, p.array, p.channels() as u8)),
                false,
            ),
            11 => (Some(b.levels()), false),
            9 => {
                let Some(key) = p.sampler_key(keys) else {
                    return state.fail(missing());
                };
                (Some(self.sample(b, key, ops)), false)
            }
            _ if format.is_none() && p.unbound_zero && slot < 16 => (None, false),
            _ => {
                let Some(f) = format else {
                    return state.fail(format!(
                        "texture {slot}: no texture bound or unsupported pixel format"
                    ));
                };
                if f.tmu_only() {
                    return state.fail(format!(
                        "texture {slot}: format {} requires a native 2D TMU read or sample",
                        f.metal
                    ));
                }
                let unsupported = if format::reference::integer(f) {
                    !matches!(p.result, 34 | 36) || p.shadow
                } else {
                    p.result != 160
                };
                if unsupported {
                    return state.fail(format!(
                        "texture {slot}: unsupported read type or operation for format {}",
                        f.metal
                    ));
                }
                if p.op == 10 && matches!(p.dimension, 0 | 2) {
                    let dimension = if p.dimension == 2 { "3D" } else { "1D" };
                    return state.fail(format!(
                        "texture {slot}: gather from a {dimension} texture is not supported"
                    ));
                }
                let mut value = match p.op {
                    5 => b.read_ms(self.coord.unwrap(), self.ms_index),
                    4 => b.read(self.coord.unwrap(), self.lod, dim, p.array),
                    0..=3 | 10 => {
                        let Some(key) = p.sampler_key(keys) else {
                            return state.fail(missing());
                        };
                        self.sample(b, key, ops)
                    }
                    op => {
                        return state.fail(format!(
                            "texture {slot}: texture operation {op} is not supported"
                        ));
                    }
                };
                if p.shadow && p.op != 10 {
                    value = b.channel(value, 0);
                }
                (Some(value), true)
            }
        };
        // SAFETY: All replacement values belong to this shader. None means
        // a matching zero and resize applies only to memory reads.
        unsafe { (ops.replace)(b.nir, self.tex, result, resize) }
    }
}

fn build(probes: &[Probe], actual: bool) -> (Vec<u8>, State) {
    let p = probes[0];
    let render = !p.compute;
    let fixture = Fixture::new(c"tmu", render);
    let mut formats = [0; SLOTS];
    let mut keys = [Key::default(); SLOTS + INLINE];
    for probe in probes {
        if probe.slot < 16 && probe.format != 0 {
            formats[probe.slot as usize] = format::lookup(probe.format).unwrap().key;
        }
        if let Some(key) = keys.get_mut(probe.sampler as usize) {
            *key = probe.key;
        }
    }
    let fetches = Cell::new(Fetches::default());
    let count = Cell::new(0);
    let wide = Cell::new(0);
    let mips = Cell::new(0);
    let mip_used = render.then_some(&mips);
    let parameter_base = if render { 16 } else { 0 };
    let inputs: Vec<_> = probes
        .iter()
        .map(|&probe| Input::insert(fixture.alu(), probe))
        .collect();
    let usage = if actual {
        // SAFETY: Both read-only scans finish before lowering can change
        // the shader. No cursor outlives its borrowed instruction stream.
        unsafe {
            let shader = pectin_texture_fixture_shader(fixture.nir, ptr::null());
            let next = pectin_texture_fixture_next();
            let resources = tmu_ffi::scan(shader, next, None);
            let units = tmu_ffi::scan(shader, next, Some(p.capacity));
            workload::combine(resources, units)
        }
    } else {
        workload::scan(probes)
    };
    let mut state = State::new(usage);
    let ctx = Lower {
        formats: Some(&formats),
        swizzles: None,
        samplers: Some(&keys),
        render,
        unbound_zero: p.unbound_zero,
        units: if p.no_units {
            ptr::null_mut()
        } else {
            state.units.as_mut_ptr()
        },
        fetches: p.compute.then_some(&fetches),
        count: Some(&count),
        wide: Some(&wide),
        forbidden: if p.forbidden { u32::MAX } else { 0 },
        capacity: p.capacity,
        memory_base: 80,
        parameter_base,
        mip_used,
        mip_base: 0,
        image: [0; 2],
        local: [0; 3],
        flush: Cell::new(false),
        error: state.error.as_mut_ptr(),
        size: state.error.len(),
        failed: Cell::new(false),
    };
    let mut pass = MaybeUninit::uninit();
    // SAFETY: The pass consumes the private fixture cursor exactly once.
    // The reference visits only matching original inputs. Production uses
    // the disjoint unit and diagnostic arrays in state through completion.
    state.progress = unsafe {
        pectin_texture_fixture_begin(fixture.nir, &mut pass);
        let pass = pass.assume_init();
        let alu = pass.alu;
        let ops = &*pass.context.cast::<Ops>();
        if actual {
            pass.run(|instr| visit(&ctx, alu, instr, ops))
        } else {
            pass.run(|instr| {
                let Some(input) = inputs.iter().find(|input| input.instr == instr) else {
                    return false;
                };
                let slot = input.probe.slot;
                let format = formats
                    .get(slot as usize)
                    .and_then(|&key| format::from_key(key));
                let b = Builder {
                    alu,
                    memory_base: 80,
                    format,
                    slot,
                    parameter_base,
                    swizzle: 0,
                    mip_slot_base: 0,
                    render,
                    mip_used,
                };
                input.reference(b, &keys, p.capacity, ops, &mut state)
            })
        }
    };
    if actual {
        state.failed = ctx.failed.get();
        state.fetches = fetches.get().masks();
        state.count = count.get();
        state.wide = wide.get();
    }
    state.mips = mips.get();
    (fixture.serialize(None), state)
}

fn diagnostic(state: &State) -> &str {
    CStr::from_bytes_until_nul(&state.error)
        .unwrap()
        .to_str()
        .unwrap()
}

pub(super) fn run(device: OfflineDevice) -> i32 {
    for actual in [false, true] {
        let (_, state) = build(&[Probe::wide()], actual);
        if !state.failed || diagnostic(&state) != "unsupported texture vector shape" {
            eprintln!(
                "wide coordinate was not rejected by {}",
                if actual { "Rust" } else { "reference" }
            );
            return 1;
        }
    }
    let mut cases = 0;
    let mut bytes = 0;
    workload::probes(|probes| {
        let (old, before) = build(probes, false);
        let (new, after) = build(probes, true);
        if before != after || old != new {
            eprintln!(
                "TMU mismatch case={cases} op={} format={} count={} bytes={}/{} units={}/{} error='{}'/'{}'",
                probes[0].op,
                probes[0].format,
                probes.len(),
                old.len(),
                new.len(),
                before.count,
                after.count,
                diagnostic(&before),
                diagnostic(&after)
            );
            std::process::exit(1);
        }
        cases += 1;
        bytes += old.len();
    });
    access::workload::decisions();
    drop(device);
    println!("TMU NIR and binding state matched {cases} shaders ({bytes} bytes)");
    0
}
