//! 1D, array, cube, 3D and depth views. Pack each captured level into
//! the same layout used by the plug-in, including all faces and slices.
use super::*;
use crate::texture::access::MAX_LEVELS;
use std::ffi::CString;

mod compare;

// Keep the numeric sampler order in tests/graphics/mfcs/tt_cases.h.
// min, mag, mip, S, T, R, border, compare, then LOD clamp and max anisotropy.
type Settings = ([u8; 8], Option<[f32; 2]>, u8);
const SAMPLERS: [Settings; 22] = [
    ([0, 0, 0, 0, 0, 0, 0, 0], None, 0),
    ([1, 1, 0, 0, 0, 0, 0, 0], None, 0),
    ([1, 1, 0, 2, 2, 2, 0, 0], None, 0),
    ([1, 1, 0, 4, 4, 4, 0, 0], None, 0),
    ([0, 0, 0, 3, 3, 3, 0, 0], None, 0),
    ([1, 1, 0, 5, 5, 5, 2, 0], None, 0),
    ([1, 1, 2, 0, 0, 0, 0, 0], None, 0),
    ([0, 0, 1, 2, 2, 2, 0, 0], None, 0),
    ([1, 1, 0, 0, 0, 0, 0, 1], None, 0),
    ([0, 0, 0, 0, 0, 0, 0, 6], None, 0),
    ([1, 1, 0, 4, 4, 4, 0, 3], None, 0),
    ([1, 1, 0, 0, 0, 2, 0, 0], None, 0),
    ([1, 1, 2, 2, 2, 2, 0, 0], Some([1.5, f32::MAX]), 0),
    ([1, 1, 2, 2, 2, 2, 0, 0], Some([0., 2.5]), 0),
    ([1, 1, 1, 2, 2, 2, 0, 0], Some([1.5, 2.5]), 0),
    ([0, 1, 2, 2, 2, 2, 0, 0], Some([1.5, f32::MAX]), 0),
    ([0, 1, 0, 2, 2, 2, 0, 0], Some([1.5, f32::MAX]), 0),
    ([1, 1, 2, 2, 2, 2, 0, 0], Some([3., 1.]), 0),
    ([1, 0, 2, 2, 2, 2, 0, 0], Some([0., 0.]), 0),
    ([1, 1, 2, 2, 2, 2, 0, 0], None, 0),
    ([1, 1, 2, 2, 2, 2, 0, 0], None, 16),
    ([1, 1, 2, 2, 2, 2, 0, 0], None, 4),
];

struct Case {
    function: CString,
    texture: Texture,
    sampler: Option<Settings>,
    parameters: [u32; 4],
    dimensions: [u32; 2],
    fragment: bool,
    write: bool,
    bpp: u32,
    tight: usize,
    size: u32,
}

#[derive(Default)]
struct Totals {
    cases: usize,
    ran: usize,
    same: usize,
    fragments: usize,
    writes: usize,
}

impl Case {
    fn read(section: &Section<'_>, raw: &[u8]) -> Option<Self> {
        let data = section.description(raw);
        let mut function = [0u8; 64];
        let [mut kind, mut format, mut sampler, mut fragment, mut write] = [0i32; 5];
        let [
            mut bpp,
            mut w,
            mut h,
            mut n,
            mut levels,
            mut ow,
            mut oh0,
            mut oh,
        ] = [0u32; 8];
        let [mut a, mut b] = [0f32; 2];
        // SAFETY: The description is terminated. %63s has 64 writable
        // bytes and every remaining conversion has its own typed slot.
        let fields = unsafe {
            sscanf(
                data.as_ptr().cast(),
                c"%63s %d %d %u %u %u %u %u %d %f %f %u %u %u %d %d".as_ptr(),
                function.as_mut_ptr().cast::<c_char>(),
                &raw mut kind,
                &raw mut format,
                &raw mut bpp,
                &raw mut w,
                &raw mut h,
                &raw mut n,
                &raw mut levels,
                &raw mut sampler,
                &raw mut a,
                &raw mut b,
                &raw mut ow,
                &raw mut oh0,
                &raw mut oh,
                &raw mut fragment,
                &raw mut write,
            )
        };
        if fields != 16
            || [bpp, w, h, n, levels, ow, oh].contains(&0)
            || levels as usize > MAX_LEVELS
            || sampler >= SAMPLERS.len() as i32
        {
            return None;
        }
        let function = CStr::from_bytes_until_nul(&function).unwrap().to_owned();
        // MTLTextureType to the independent MFCS_TEX_* numbers in mfcs.h.
        let (kind, layers) = match kind {
            0 => (1, n),
            1 => (2, n),
            3 => (3, n),
            5 => (5, 6),
            6 => (7, 6 * n),
            7 => (4, n),
            _ => (0, n),
        };
        let mut texture = Texture {
            width: w,
            height: h,
            pixel_format: format as u32,
            kind,
            layers,
            levels,
            ..Texture::default()
        };
        let mut tight = 0;
        let mut size = 0;
        for l in 0..levels as usize {
            let (bytes, rows) = shape(&texture, bpp, l);
            let pitch = bytes.next_multiple_of(64);
            texture.level_pitch[l] = pitch;
            texture.level_offset[l] = size;
            size = (size + pitch * rows).next_multiple_of(256);
            tight += bytes as usize * rows as usize;
        }
        texture.pitch = texture.level_pitch[0];
        Some(Self {
            function,
            texture,
            sampler: SAMPLERS.get(sampler as usize).copied(),
            parameters: [ow, oh0.max(1), a.to_bits(), b.to_bits()],
            dimensions: [ow, oh],
            fragment: fragment != 0,
            write: write != 0,
            bpp,
            tight,
            size,
        })
    }

    // Map tight rows in level, layer and scanline order to GPU addresses.
    fn rows(&self, mut row: impl FnMut(usize, u32, usize, core::ops::Range<usize>)) {
        let mut tight = 0;
        for l in 0..self.texture.levels as usize {
            let (bytes, rows) = shape(&self.texture, self.bpp, l);
            let mut offset = self.texture.level_offset[l] as usize;
            for r in 0..rows {
                let end = tight + bytes as usize;
                row(l, r, offset, tight..end);
                tight = end;
                offset += self.texture.level_pitch[l] as usize;
            }
        }
    }

    fn submit(
        &self,
        run: &mut Run,
        name: &str,
        stages: (&[u8], Option<&[u8]>),
        input: &Input<'_>,
        totals: &mut Totals,
    ) -> bool {
        let (code, vertex) = stages;
        if !self.fragment {
            return Compute::make(run, (&self.function, code))
                .is_some_and(|pipeline| input.dispatch(run, name, &pipeline, &self.parameters));
        }
        let Some(vertex) = vertex else { return false };
        totals.fragments += 1;
        let mut desc = Descriptor::target_fixture(vertex, c"tt_vs", &self.function, 125, None);
        desc.split_fragment(code);
        let mut error = [0; 512];
        // SAFETY: Both captured modules and names stay live through creation.
        let pipeline = unsafe { render::Pipeline::create(&desc, &mut error) };
        check!(run, pipeline.is_some(), "{name}: {}", message(&error));
        let mut buffer = run.buffer(256, c"tt_prm").expect("texture parameters");
        for (word, value) in self.parameters.into_iter().enumerate() {
            buffer.write_at(word * 4, &value.to_ne_bytes());
        }
        pipeline.is_some_and(|pipeline| {
            let ok = input.draw(&pipeline, Some(&buffer), &mut error);
            check!(run, ok, "{name}: draw: {}", message(&error));
            ok
        })
    }

    fn execute(
        &self,
        run: &mut Run,
        section: &Section<'_>,
        raw: &[u8],
        vertex: Option<&[u8]>,
        totals: &mut Totals,
    ) {
        let name = String::from_utf8_lossy(raw);
        let [ow, oh] = self.dimensions;
        let size = ow * oh * 16;
        let reference_size = if self.write {
            self.tight
        } else {
            size as usize
        };
        let texels = section
            .file(raw, b".tex")
            .filter(|bytes| bytes.len() == self.tight);
        let reference = section
            .file(raw, b".ref")
            .filter(|bytes| bytes.len() == reference_size);
        let (Some(texels), Some(reference)) = (texels, reference) else {
            check!(run, false, "{name}: incomplete case");
            return;
        };
        let mut source = run.buffer(self.size, c"tt_tex").expect("texture");
        self.rows(|_, _, offset, range| source.write_at(offset, &texels[range]));
        let sampler = self
            .sampler
            .map_or_else(Sampler::default, |(fields, lod, aniso)| {
                Sampler::typed(fields, lod, aniso)
            });
        let mut output = run
            .buffer(size.next_multiple_of(256), c"tt_out")
            .expect("texture output");
        output.fill_prefix(size as usize, 0);
        let input = Input {
            source: &source,
            texture: self.texture,
            sampler,
            output: &output,
            dimensions: self.dimensions,
        };
        let code = section.module(run, self.function.to_bytes());
        let ok = code
            .as_deref()
            .is_some_and(|code| self.submit(run, &name, (code, vertex), &input, totals));
        totals.writes += usize::from(self.write);
        if !ok {
            return;
        }
        totals.ran += 1;
        if run.hardware {
            let (bad, worst) = if self.write {
                self.writes(&name, &source, &reference)
            } else {
                // SAFETY: The output prefix was zeroed before the synchronous job.
                let bytes = unsafe { output.prefix(size as usize) };
                dump(b"tt", raw, b"out", bytes);
                self.reads(section, raw, bytes, &reference)
            };
            check!(
                run,
                bad == 0,
                "{name}: {bad} values differ from Apple's GPU (worst {worst})"
            );
            if bad == 0 {
                totals.same += 1;
                run.passed += 1;
            }
        }
    }
}

// All faces of a cube remain present at each level. Only a 3D texture
// halves the number of images along with its width and height.
fn shape(texture: &Texture, bpp: u32, level: usize) -> (u32, u32) {
    let dimension = |value: u32| (value >> level).max(1);
    let images = if texture.kind == 4 {
        dimension(texture.layers)
    } else {
        texture.layers
    };
    (
        dimension(texture.width) * bpp,
        dimension(texture.height) * images,
    )
}

pub(super) fn run(run: &mut Run, section: Section<'_>) {
    let Some(list) = section.list("texture types") else {
        return;
    };
    let vertex = section.module(run, b"tt_vs");
    let mut totals = Totals::default();
    for raw in lines(&list) {
        totals.cases += 1;
        let Some(case) = Case::read(&section, raw) else {
            check!(
                run,
                false,
                "{}: bad description",
                String::from_utf8_lossy(raw)
            );
            continue;
        };
        case.execute(run, &section, raw, vertex.as_deref(), &mut totals);
    }
    let Totals {
        cases,
        ran,
        same,
        fragments,
        writes,
    } = totals;
    let suffix = if run.hardware {
        ""
    } else {
        " (their output is compared with --hw)"
    };
    println!(
        "  texture types: {ran} of {cases} cases run ({fragments} fragment draws, {writes} texture writes){suffix}"
    );
    if run.hardware {
        let suffix = if same == ran && ran == cases {
            ": all"
        } else {
            ""
        };
        println!("  texture types: {same} of {ran} match Apple's GPU{suffix}");
    }
}
