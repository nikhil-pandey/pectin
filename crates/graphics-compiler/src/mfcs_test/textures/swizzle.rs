//! Read and sample the captured swizzled views through compute and fragment
//! functions, then reuse the same pipeline for three shadow-cache frames.
use super::*;
use pectin_graphics_v3d::compiler::mfcs;

// Metal address modes and border colors from tests/graphics/mfcs/swz_cases.h.
const SAMPLERS: [[u8; 3]; 4] = [[0, 4, 0], [1, 0, 0], [1, 5, 2], [0, 2, 0]];
const FORMATS: [(u32, u32); 8] = [
    (70, 4),
    (80, 4),
    (1, 1),
    (10, 1),
    (30, 2),
    (115, 8),
    (125, 16),
    (110, 8),
];

struct Pipelines {
    read: Option<Compute>,
    sample: Option<Compute>,
    fragment: Option<render::Pipeline>,
}

impl Pipelines {
    fn new(run: &mut Run, section: &Section<'_>) -> Self {
        let [r, s, v, f] = [b"swz_read".as_slice(), b"swz_sample", b"swz_vs", b"swz_fs"]
            .map(|function| section.module(run, function));
        let read = r
            .as_deref()
            .and_then(|code| Compute::make(run, (c"swz_read", code)));
        let sample = s
            .as_deref()
            .and_then(|code| Compute::make(run, (c"swz_sample", code)));
        let fragment = v.as_deref().zip(f.as_deref()).and_then(|(v, f)| {
            let mut desc = Descriptor::target_fixture(v, c"swz_vs", c"swz_fs", 125, None);
            desc.split_fragment(f);
            let mut error = [0; 512];
            // SAFETY: Both modules and names live through creation.
            let pipeline = unsafe { render::Pipeline::create(&desc, &mut error) };
            check!(
                run,
                pipeline.is_some(),
                "swz_vs + swz_fs: {}",
                message(&error)
            );
            pipeline
        });
        Self {
            read,
            sample,
            fragment,
        }
    }
}

struct Case {
    kind: usize,
    texture: Texture,
    sampler: [u8; 3],
    dimensions: [u32; 2],
    row: u32,
}

#[derive(Default)]
struct Totals {
    cases: usize,
    ran: usize,
    same: usize,
    kinds: [usize; 3],
    matched: [usize; 3],
}

impl Case {
    fn read(section: &Section<'_>, raw: &[u8]) -> Option<Self> {
        let data = section.description(raw);
        let mut action = [0u8; 16];
        let [
            mut pixel_format,
            mut width,
            mut height,
            mut swizzle,
            mut ow,
            mut oh,
        ] = [0u32; 6];
        let mut sampler = 0i32;
        // SAFETY: The description is terminated. %15s has 16 writable
        // bytes and the remaining conversions have matching integer slots.
        let fields = unsafe {
            sscanf(
                data.as_ptr().cast(),
                c"%15s %u %u %u %x %d %u %u".as_ptr(),
                action.as_mut_ptr().cast::<c_char>(),
                &raw mut pixel_format,
                &raw mut width,
                &raw mut height,
                &raw mut swizzle,
                &raw mut sampler,
                &raw mut ow,
                &raw mut oh,
            )
        };
        if fields != 8 {
            return None;
        }
        let sampler = *SAMPLERS.get(sampler as usize)?;
        let kind = match CStr::from_bytes_until_nul(&action).unwrap().to_bytes() {
            b"read" => 0,
            b"sample" => 1,
            _ => 2,
        };
        let bpp = FORMATS
            .into_iter()
            .find(|&(format, _)| format == pixel_format)
            .map_or(0, |(_, bpp)| bpp);
        let row = width * bpp;
        let texture = Texture {
            width,
            height,
            pitch: row.next_multiple_of(64),
            pixel_format,
            swizzle,
            ..Texture::default()
        };
        Some(Self {
            kind,
            texture,
            sampler,
            dimensions: [ow, oh],
            row,
        })
    }

    fn execute(
        &self,
        run: &mut Run,
        section: &Section<'_>,
        raw: &[u8],
        pipelines: &Pipelines,
        totals: &mut Totals,
    ) {
        let name = String::from_utf8_lossy(raw);
        let [ow, oh] = self.dimensions;
        let size = ow * oh * 16;
        let (h, pitch) = (self.texture.height, self.texture.pitch);
        let texels = section
            .file(raw, b".tex")
            .filter(|v| self.row != 0 && v.len() == self.row as usize * h as usize);
        let reference = section
            .file(raw, b".ref")
            .filter(|v| v.len() == size as usize);
        let (Some(texels), Some(reference)) = (texels, reference) else {
            check!(run, false, "{name}: incomplete case");
            return;
        };
        totals.kinds[self.kind] += 1;
        let mut source = run.buffer(pitch * h, c"swz_tex").expect("swizzled texture");
        for (y, row) in texels.chunks_exact(self.row as usize).enumerate() {
            source.write_at(y * pitch as usize, row);
        }
        let [linear, address, border] = self.sampler;
        let sampler = if self.kind == 0 {
            Sampler::default()
        } else {
            Sampler::typed([linear, linear, 0, address, address, 0, border, 0], None, 0)
        };
        let mut output = run
            .buffer(size.next_multiple_of(256), c"swz_out")
            .expect("swizzle output");
        output.fill_prefix(size as usize, 0);
        let input = Input {
            source: &source,
            texture: self.texture,
            sampler,
            output: &output,
            dimensions: self.dimensions,
        };
        let ok = match self.kind {
            0 => pipelines
                .read
                .as_ref()
                .is_some_and(|kernel| input.dispatch(run, &name, kernel, &[])),
            1 => pipelines
                .sample
                .as_ref()
                .is_some_and(|kernel| input.dispatch(run, &name, kernel, &self.dimensions)),
            _ => pipelines.fragment.as_ref().is_some_and(|pipeline| {
                let mut error = [0; 512];
                let ok = input.draw(pipeline, None, &mut error);
                check!(run, ok, "{name}: draw: {}", message(&error));
                ok
            }),
        };
        if !ok {
            return;
        }
        totals.ran += 1;
        if run.hardware {
            // SAFETY: The output prefix was zeroed before the synchronous job.
            let bytes = unsafe { output.prefix(size as usize) };
            dump(b"swz", raw, b"out", bytes);
            let (bad, worst) = differences(&name, ow, bytes, &reference, |a| {
                if self.kind == 0 {
                    1e-3 + 1e-3 * a.abs()
                } else {
                    // Bilinear weights can round on non-power-of-two textures.
                    4e-3 + 3e-3 * a.abs() + if linear != 0 { 1. / 512. } else { 0. }
                }
            });
            check!(
                run,
                bad == 0,
                "{name}: {bad} channels differ from Apple's GPU (worst {worst:.2} x tolerance)"
            );
            if bad == 0 {
                totals.same += 1;
                totals.matched[self.kind] += 1;
                run.passed += 1;
            }
        }
    }
}

fn shadow_frames(run: &mut Run, pipeline: &render::Pipeline) {
    // SAFETY: The compiler locks the shadow cache and drops references
    // to the named allocation before the caller frees it.
    unsafe extern "C" {
        fn mfcs_invalidate_bo(handle: u32);
    }
    const N: usize = 32;
    let sources: [Buffer; N] = core::array::from_fn(|i| {
        let mut buffer = run
            .buffer(64 * 64 * 4, c"shws_tex")
            .expect("shadow texture");
        buffer.fill(i as u8);
        buffer
    });
    let output = run
        .buffer(16 * 16 * 16, c"shws_out")
        .expect("shadow output");
    mfcs::shadow_frame();
    let mut error = [0; 512];
    let mut bad = 0;
    let frames: [(u32, u32); 3] = core::array::from_fn(|frame| {
        for (i, source) in sources.iter().enumerate() {
            let generation = 1000 + i as u64 + if frame == 2 && i == 5 { 500 } else { 0 };
            let input = Input {
                source,
                texture: Texture {
                    width: 64,
                    height: 64,
                    pitch: 256,
                    pixel_format: 80,
                    generation,
                    ..Texture::default()
                },
                sampler: Sampler::fixture(false, false, [0; 3], true),
                output: &output,
                dimensions: [16, 16],
            };
            if !input.draw(pipeline, None, &mut error) {
                if bad < 2 {
                    check!(run, false, "shadow working set: draw: {}", message(&error));
                }
                bad += 1;
            }
        }
        mfcs::shadow_frame()
    });
    let [(h0, m0), (h1, m1), (h2, m2)] = frames;
    println!(
        "  shadow cache, {N} textures per frame: frame 1 h={h0} m={m0}, frame 2 (unchanged) h={h1} m={m1}, frame 3 (one changed) h={h2} m={m2}"
    );
    check!(
        run,
        bad == 0 && m0 == N as u32 && h1 == N as u32 && m1 == 0 && h2 == N as u32 - 1 && m2 == 1,
        "shadow cache: a frame of {N} unchanged textures missed (h={h1} m={m1}, then h={h2} m={m2})"
    );
    if bad == 0 {
        run.passed += 1;
    }
    for source in sources {
        // SAFETY: Every draw has completed and this source is still live.
        unsafe { mfcs_invalidate_bo(source.address().0) };
    }
}

pub(super) fn run(run: &mut Run, section: Section<'_>) {
    let Some(list) = section.list("texture swizzles") else {
        return;
    };
    let pipelines = Pipelines::new(run, &section);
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
        case.execute(run, &section, raw, &pipelines, &mut totals);
    }
    if let Some(pipeline) = &pipelines.fragment {
        shadow_frames(run, pipeline);
    }
    drop(pipelines);
    let Totals {
        cases,
        ran,
        same,
        kinds: [r, c, f],
        matched: [rr, rc, rf],
    } = totals;
    let suffix = if run.hardware {
        ""
    } else {
        " (their output is compared with --hw)"
    };
    println!(
        "  texture swizzles: {ran} of {cases} cases run ({r} reads, {c} compute samples, {f} fragment samples){suffix}"
    );
    if run.hardware {
        let suffix = if same == ran && ran == cases {
            ": all"
        } else {
            ""
        };
        println!(
            "  texture swizzles: {same} of {ran} match Apple's GPU (reads {rr}/{r}, compute samples {rc}/{c}, fragment samples {rf}/{f}){suffix}"
        );
    }
}
