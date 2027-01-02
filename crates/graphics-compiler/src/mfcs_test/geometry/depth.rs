//! dep_capture draws a reference quad at depth 0.75, then eight biased
//! strips. V3D's slope quantization permits a single-row shift only in a
//! strip where the sampled row count is exactly one off.
use super::super::dump;
use super::*;
use std::fmt::Write;

struct Case {
    width: u32,
    height: u32,
    reference_count: u32,
    strip_count: u32,
    compare: u32,
    bias: f32,
    slope: f32,
    clamp: f32,
}

impl Case {
    fn read(section: &Section<'_>, raw: &[u8]) -> Option<Self> {
        let data = section.description(raw);
        let [
            mut width,
            mut height,
            mut reference_count,
            mut strip_count,
            mut compare,
        ] = [0u32; 5];
        let [mut bias, mut slope, mut clamp] = [0f32; 3];
        // SAFETY: Input ends in NUL, and the five %u and three %g
        // destinations are exclusive native unsigned and float slots.
        let fields = unsafe {
            sscanf(
                data.as_ptr().cast(),
                c"%u %u %u %u %u %g %g %g".as_ptr(),
                &raw mut width,
                &raw mut height,
                &raw mut reference_count,
                &raw mut strip_count,
                &raw mut compare,
                &raw mut bias,
                &raw mut slope,
                &raw mut clamp,
            )
        };
        (fields == 8 && width != 0 && height != 0 && reference_count != 0 && strip_count != 0)
            .then_some(Self {
                width,
                height,
                reference_count,
                strip_count,
                compare,
                bias,
                slope,
                clamp,
            })
    }

    fn compare(&self, name: &str, pitch: u32, got: &[u8], expected: &[u8]) -> usize {
        let mut shifts = [0i32; 8];
        let (mut v3d, mut apple) = (String::new(), String::new());
        for (i, shift) in shifts.iter_mut().enumerate() {
            let x = i * 8 + 4;
            if x >= self.width as usize {
                break;
            }
            let rows = |bytes: &[u8], stride: u32| {
                bytes
                    .chunks_exact(stride as usize)
                    .filter(|row| row[x * 4] != 0)
                    .count() as i32
            };
            let (a, b) = (rows(got, pitch), rows(expected, self.width * 4));
            *shift = a - b;
            write!(v3d, " {a}").unwrap();
            write!(apple, " {b}").unwrap();
        }
        let mut slope_rows = 0;
        let bad = rgba_difference(name, "Apple", got, expected, self.width, pitch, |x, _| {
            let shifted = self.slope != 0. && x / 8 < 8 && shifts[x / 8].abs() == 1;
            slope_rows += usize::from(shifted);
            shifted
        });
        println!(
            "  {name}: rows drawn per strip: V3D{v3d}, Apple{apple}; {bad} of {} pixels differ ({slope_rows} more in a strip one row off: V3D's slope precision)",
            self.width * self.height
        );
        bad
    }
}

pub(super) fn run(run: &mut Run, section: Section<'_>) {
    let label = "depth state";
    let Some(list) = section.list(label) else {
        return;
    };
    let vertex = section.file(b"dep_vs", b".bc");
    let fragment = section.file(b"dep_fs", b".bc");
    let mut error = [0; 512];
    let pipeline = if let (Some(vs), Some(fs)) = (&vertex, &fragment) {
        let mut desc = Descriptor::target_fixture(vs, c"dep_vs", c"dep_fs", 70, None);
        desc.split_fragment(fs);
        desc.state.depth_stencil(252, 0);
        // SAFETY: Both shader modules and names outlive this creation.
        let pipeline = unsafe { render::Pipeline::create(&desc, &mut error) };
        check!(run, pipeline.is_some(), "dep: {}", message(&error));
        pipeline
    } else {
        check!(run, false, "dep: no dep_vs.bc / dep_fs.bc");
        None
    };
    let mut totals = Totals::default();
    if let Some(pipeline) = pipeline {
        for raw in lines(&list) {
            totals.cases += 1;
            let name = format!("dep {}", String::from_utf8_lossy(raw));
            let case = Case::read(&section, raw);
            let vertices = section.file(raw, b".vtx");
            let reference = section.file(raw, b".out");
            let (Some(case), Some(vertices), Some(reference)) = (case, vertices, reference) else {
                check!(run, false, "{name}: incomplete case");
                continue;
            };
            let (width, height) = (case.width, case.height);
            if vertices.len() != case.reference_count.wrapping_add(case.strip_count) as usize * 32
                || reference.len() != width as usize * height as usize * 4
            {
                check!(run, false, "{name}: incomplete case");
                continue;
            }
            let pitch = (width * 4).next_multiple_of(64);
            let mut target = run
                .buffer(pitch * height, c"dep_tex")
                .expect("depth target");
            let mut buffer = run
                .buffer(vertices.len().next_multiple_of(256) as u32, c"dep_vtx")
                .expect("depth input");
            target.fill(0x5a);
            buffer.write_at(0, &vertices);
            let mut pass = Pass::capture(width, height);
            pass.color_target(0, 70, target.address(), pitch, 2, 1);
            pass.clear_color(0, [0.1, 0.2, 0.3, 0.]);
            pass.clear_depth(252, 1.);
            let mut draw = DrawState::new(pipeline.raw(), width, height, 3, case.reference_count);
            draw.vertex_buffer(0, buffer.binding(0, vertices.len() as u32), 0);
            draw.depth(7, 1);
            // SAFETY: Both draw ranges index the same complete vertex
            // upload. The BOs and single pipeline outlive the entire pass.
            let result = unsafe {
                render::encode(&pass, &mut error, |pass, error| {
                    if !draw.submit(pass, error) {
                        return false;
                    }
                    draw.depth(case.compare as u8, 0);
                    draw.bias(case.bias, case.slope, case.clamp);
                    draw.vertices(case.reference_count, case.strip_count);
                    draw.submit(pass, error)
                })
            };
            check!(run, result.is_some(), "{name}: {}", message(&error));
            totals.ran += usize::from(result.is_some());
            if result.is_some() && run.hardware {
                // SAFETY: The target was initialized, including padding.
                let bytes = unsafe { target.bytes() };
                dump(b"dep", raw, b"out", bytes);
                let bad = case.compare(&name, pitch, bytes, &reference);
                check!(run, bad == 0, "{name}: differs from Apple's GPU");
                totals.matched(run, bad);
            }
            drop(target);
            drop(buffer);
        }
    }
    totals.report(run, label, "Apple's GPU");
}
