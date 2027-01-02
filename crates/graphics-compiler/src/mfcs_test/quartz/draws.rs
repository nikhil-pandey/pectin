//! Reconstruct the draws and pipeline constants recorded by qcrp_capture.m.
//! Preserve capture order, including refused pipelines and unchanged targets.
use super::*;
use crate::mfcs_test::device::Buffer;
use crate::pass::creation::Descriptor as Pass;

#[derive(Default)]
struct Totals {
    cases: usize,
    made: usize,
    same: usize,
    refused: usize,
    blank: usize,
}

pub(super) struct Case {
    pub(super) template: Template,
    draw: DrawState,
    buffers: Vec<Buffer>,
    pub(super) textures: Vec<[u32; 6]>,
    pub(super) target: [u32; 3],
    pub(super) premultiply: bool,
    pub(super) linear: bool,
    pub(super) linear8: bool,
    pub(super) changed: i64,
}

fn viewport(line: &CStr) -> Option<[f64; 6]> {
    let mut values = [0.; 6];
    let [x, y, w, h, near, far] = &mut values;
    // SAFETY: The captured line is terminated. All six %lf conversions
    // have distinct writable doubles.
    let count = unsafe {
        sscanf(
            line.as_ptr(),
            c"viewport %lf %lf %lf %lf %lf %lf".as_ptr(),
            &raw mut *x,
            &raw mut *y,
            &raw mut *w,
            &raw mut *h,
            &raw mut *near,
            &raw mut *far,
        )
    };
    (count == 6).then_some(values)
}

impl Case {
    fn load(
        run: &mut Run,
        section: &Section<'_>,
        raw: &[u8],
        names: &mut [CString; 2],
    ) -> Option<Self> {
        let name = String::from_utf8_lossy(raw);
        let file = path::<1200>(section.directory, &[b"qcrp/", raw, b".txt"].concat());
        let Some(code) = read(&file) else {
            check!(run, false, "{name}: no {}", file.to_string_lossy());
            return None;
        };
        let mut case = Self {
            template: Template {
                names: names.clone(),
                ..Template::default()
            },
            draw: DrawState::capture(),
            buffers: Vec::new(),
            textures: Vec::new(),
            target: [0; 3],
            premultiply: false,
            linear: false,
            linear8: false,
            changed: -1,
        };
        let mut complete = true;
        for line in records::<512>(&code) {
            if let Some(both) = case.template.stage(&line) {
                complete &= both;
            } else if line.to_bytes().starts_with(b"target_premul") {
                case.premultiply = true;
            } else if let Some(target) = numbers(&line, b"target") {
                case.target = target;
            } else if let Some(vp) = viewport(&line) {
                case.draw.captured_viewport(vp);
            } else if let Some(bounds) = numbers(&line, b"scissor") {
                case.draw.scissor(bounds);
            } else if let Some([mode, winding]) = numbers(&line, b"cull") {
                case.draw.cull(mode as u8, winding as u8);
            } else if let Some([slot, size]) =
                numbers(&line, b"vbuf").or_else(|| numbers(&line, b"fbuf"))
                && slot < BUFFERS as u32
                && case.buffers.len() < 80
            {
                let vertex = line.to_bytes()[0] == b'v';
                let kind = if vertex { "vb" } else { "fb" };
                let data = section.file(raw, format!(".{kind}{slot}").as_bytes());
                let Some(data) = data.filter(|v| v.len() == size as usize) else {
                    complete = false;
                    break;
                };
                let mut buffer = run
                    .buffer(size.next_multiple_of(256), c"qcrp_buf")
                    .expect("draw buffer");
                buffer.write_at(0, &data);
                if vertex {
                    case.draw
                        .vertex_buffer(slot as usize, buffer.binding(0, size), 0);
                } else {
                    case.draw
                        .fragment_buffer(slot as usize, buffer.binding(0, size));
                }
                case.buffers.push(buffer);
            } else if let Some(texture) = numbers::<6>(&line, b"ftex")
                && case.textures.len() < 16
            {
                case.linear8 |= matches!(texture[3], 70 | 71 | 80 | 81);
                case.textures.push(texture);
            } else if line.to_bytes().starts_with(b"fsamp") {
                case.linear |= sampler(&line, &mut case.draw);
            } else if let Some([primitive, first, count, instances]) = numbers(&line, b"draw") {
                case.draw
                    .command(primitive as u8, first, count, instances, None);
            } else if let Some([primitive, count, kind, instances]) = numbers(&line, b"drawindexed")
                && case.buffers.len() < 80
            {
                let Some(data) = section.file(raw, b".ix") else {
                    complete = false;
                    break;
                };
                let mut buffer = run
                    .buffer(data.len().next_multiple_of(256) as u32, c"qcrp_ix")
                    .expect("index buffer");
                buffer.write_at(0, &data);
                case.draw.command(
                    primitive as u8,
                    0,
                    count,
                    instances,
                    Some((kind == 1, buffer.binding(0, 0))),
                );
                case.buffers.push(buffer);
            } else if line.to_bytes().starts_with(b"changed") {
                // SAFETY: The record is terminated and Darwin long is i64.
                unsafe {
                    sscanf(
                        line.as_ptr(),
                        c"changed %ld".as_ptr(),
                        &raw mut case.changed,
                    )
                };
            } else {
                case.template.description(&line);
            }
        }
        names.clone_from(&case.template.names);
        let [w, h, pf] = case.target;
        let valid = complete && w != 0 && h != 0 && bpp(pf) != 0;
        check!(run, valid, "{name}: incomplete replay description");
        valid.then_some(case)
    }

    fn bind_textures(&mut self, run: &Run, buffers: &mut Vec<Buffer>) -> Result<(), String> {
        for &[slot, width, height, pixel_format, kind, depth] in &self.textures {
            if !matches!(kind, 2 | 7) || slot >= SLOTS as u32 {
                return Err(format!(
                    "texture {slot} of type {kind} ({width}x{height}x{depth})"
                ));
            }
            // A 3D color cube has consecutive slices at the same pitch.
            let layers = if kind == 7 { depth.max(1) } else { 1 };
            let pitch = width * bpp(pixel_format);
            let size = (pitch * height * layers).next_multiple_of(256);
            let mut texture = run.buffer(size, c"qcrp_tex").expect("QuartzCore texture");
            compare::pattern(
                &mut texture,
                width,
                height * layers,
                pixel_format,
                slot,
                false,
            );
            let (handle, va) = texture.address();
            self.draw.texture(
                slot as usize,
                Texture {
                    handle,
                    va,
                    width,
                    height,
                    pitch,
                    pixel_format,
                    kind: if kind == 7 { 4 } else { 0 },
                    layers,
                    ..Texture::default()
                },
            );
            buffers.push(texture);
        }
        Ok(())
    }

    fn execute(
        &mut self,
        run: &mut Run,
        section: &Section<'_>,
        raw: &[u8],
        cache: &mut Cache,
        totals: &mut Totals,
    ) {
        let name = String::from_utf8_lossy(raw);
        let program = match self.template.prepare(section, cache, false) {
            Ok(value) => value,
            Err(PreparationError::Missing(error)) => {
                check!(run, false, "{name}: {error}");
                return;
            }
            Err(PreparationError::Constants(stage, error)) => {
                check!(run, false, "{name} {stage} constants: {error}");
                return;
            }
        };
        let mut error = [0; 512];
        let mut textures = Vec::new();
        let Some(pipeline) = program.create(&mut error) else {
            println!("  {name}: not translated: {}", message(&error));
            totals.refused += 1;
            return;
        };
        if let Err(reason) = self.bind_textures(run, &mut textures) {
            println!("  {name}: not translated: {reason}");
            totals.refused += 1;
            return;
        }
        totals.made += 1;
        let [width, height, pixel_format] = self.target;
        let pitch = width * bpp(pixel_format);
        let size = pitch * height;
        let mut target = run
            .buffer(size.next_multiple_of(256), c"qcrp_rt")
            .expect("QuartzCore target");
        self.initialize(&mut target);
        let mut pass = Pass::capture(width, height);
        pass.color_target(0, pixel_format, target.address(), pitch, 1, 1);
        self.draw.pipeline(pipeline.raw());
        // SAFETY: Retain the pipeline, captured uploads and textures through
        // both polls and the complete pass. The target has its own allocation.
        let ready = unsafe { self.draw.ready(&mut error) };
        check!(
            run,
            ready >= 0,
            "{name}: mfrp_draw_ready: {}",
            message(&error)
        );
        // SAFETY: No borrow of a mapped resource overlaps the synchronous draw.
        let good = unsafe {
            render::encode(&pass, &mut error, |pass, error| {
                self.draw.submit(pass, error)
            })
            .is_some()
        };
        check!(run, good, "{name}: draw: {}", message(&error));
        if good {
            // SAFETY: The same pipeline and bindings remain live after the draw.
            let after = unsafe { self.draw.ready(&mut error) };
            check!(
                run,
                after == 1,
                "{name}: variant not ready after its draw ({})",
                message(&error)
            );
            if run.hardware && self.compare(run, section, raw, &target, size as usize) {
                totals.same += 1;
            }
        }
        totals.blank += usize::from(self.changed == 0);
    }
}

pub(in crate::mfcs_test) fn replay(run: &mut Run, directory: &CStr) {
    let section = Section {
        directory,
        folder: "qcrp",
    };
    let Some(list) = section.list("QuartzCore render pipelines") else {
        return;
    };
    let mut cache = Cache::default();
    let mut totals = Totals::default();
    let mut names = [CString::default(), CString::default()];
    for raw in lines(&list) {
        totals.cases += 1;
        if let Some(mut case) = Case::load(run, &section, raw, &mut names) {
            case.execute(run, &section, raw, &mut cache, &mut totals);
        }
    }
    let Totals {
        cases,
        made,
        same,
        refused,
        blank,
    } = totals;
    let suffix = if run.hardware {
        ""
    } else {
        " (their output is compared with --hw)"
    };
    println!(
        "  QuartzCore render pipelines: {made} of {cases} made and drawn ({blank} draw no pixel on Apple's GPU either), {refused} not translated{suffix}"
    );
    if run.hardware && same == made {
        println!("  QuartzCore render pipelines: all {same} drawn match Apple's GPU");
    }
}
