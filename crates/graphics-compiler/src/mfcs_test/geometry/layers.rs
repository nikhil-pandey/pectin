//! lay_capture and pt_capture both use arrays of 48-byte vertices and
//! tightly packed Apple images. The V3D layout aligns rows to 64 bytes
//! and slices to 256, including slices outside the render pass.
use super::super::dump;
use super::*;
use core::ffi::c_char;

enum Mode {
    Layered {
        base: u32,
        length: u32,
        load: u32,
        depth: u32,
        instances: u32,
    },
    Points {
        viewport: [u32; 4],
    },
}

struct Case {
    vertex: [u8; 64],
    fragment: [u8; 64],
    format: u32,
    width: u32,
    height: u32,
    slices: u32,
    primitive: u32,
    count: u32,
    bpp: u32,
    mode: Mode,
    complete: bool,
}

impl Case {
    fn parse(data: &[u8], layered: bool) -> Self {
        let data = CStr::from_bytes_until_nul(data).expect("terminated capture descriptor");
        let (mut vertex, mut fragment) = ([0u8; 64], [0u8; 64]);
        let [mut format, mut width, mut height, mut slices] = [0u32; 4];
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g] = [0u32; 7];
        let fields = if layered {
            c"%63s %63s %u %u %u %u %u %u %u %u %u %u %u"
        } else {
            c"%63s %63s %u %u %u %u %u %u %u %u %u %u"
        };
        // SAFETY: The section supplies a terminated descriptor. Each
        // 64-byte name fits %63s plus NUL. The fixed formats use ten or
        // eleven separate unsigned int outputs in the order below.
        let got = unsafe {
            sscanf(
                data.as_ptr().cast(),
                fields.as_ptr(),
                vertex.as_mut_ptr().cast::<c_char>(),
                fragment.as_mut_ptr().cast::<c_char>(),
                &raw mut format,
                &raw mut width,
                &raw mut height,
                &raw mut slices,
                &raw mut a,
                &raw mut b,
                &raw mut c,
                &raw mut d,
                &raw mut e,
                &raw mut f,
                &raw mut g,
            )
        };
        let (mode, primitive, count, bpp, complete) = if layered {
            (
                Mode::Layered {
                    base: a,
                    length: b,
                    load: c,
                    depth: d,
                    instances: g,
                },
                e,
                f,
                if format == 115 { 8 } else { 4 },
                got == 13 && a.wrapping_add(b) <= slices,
            )
        } else {
            (
                Mode::Points {
                    viewport: [c, d, e, f],
                },
                a,
                b,
                if format == 125 { 16 } else { 4 },
                got == 12 && e != 0 && f != 0,
            )
        };
        Self {
            vertex,
            fragment,
            format,
            width,
            height,
            slices,
            primitive,
            count,
            bpp,
            mode,
            complete: complete && width != 0 && height != 0 && count != 0 && slices != 0,
        }
    }

    fn image_size(&self) -> usize {
        self.width as usize * self.height as usize * self.bpp as usize
    }

    fn on_edge(&self, vertices: &[u8], x: u32, y: u32) -> bool {
        let triangles = match self.primitive {
            3 => self.count / 3,
            4 => self.count.saturating_sub(2),
            _ => return false,
        };
        let (cx, cy) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
        for t in 0..triangles {
            let start = if self.primitive == 3 { 3 * t } else { t };
            let points = [0, 1, 2].map(|k| {
                let v = &vertices[(start + k) as usize * 48..];
                let xy = v.as_chunks::<4>().0;
                let x = f64::from(f32::from_ne_bytes(xy[0]));
                let y = f64::from(f32::from_ne_bytes(xy[1]));
                (
                    (x + 1.) * 0.5 * f64::from(self.width),
                    (1. - y) * 0.5 * f64::from(self.height),
                )
            });
            for i in 0..3 {
                let (ax, ay) = points[i];
                let (bx, by) = points[(i + 1) % 3];
                let (dx, dy) = (bx - ax, by - ay);
                let length = (dx * dx + dy * dy).sqrt();
                if length <= 0. {
                    continue;
                }
                let distance = ((cx - ax) * dy - (cy - ay) * dx).abs() / length;
                let along = ((cx - ax) * dx + (cy - ay) * dy) / (length * length);
                if distance <= 1. / 64. && (0.0..=1.0).contains(&along) {
                    return true;
                }
            }
        }
        false
    }

    fn matches(&self, got: [f32; 4], expected: [f32; 4]) -> bool {
        (0..4).all(|c| {
            let limit = if matches!(self.mode, Mode::Points { .. }) && self.format == 125 && c < 2 {
                0.01
            } else {
                tolerance(self.format, expected[c].into())
            };
            f64::from((got[c] - expected[c]).abs()) <= limit
        })
    }

    fn compare(
        &self,
        name: &str,
        vertices: &[u8],
        reference: &[u8],
        target: &[u8],
        pitch: u32,
        stride: u32,
    ) -> bool {
        let mut bad = 0;
        let (mut untouched, mut covered, mut ties) = (0, 0, 0);
        let (mut drawn_v3d, mut drawn_apple) = (0, 0);
        let bytes = self.bpp as usize;
        for slice in 0..self.slices {
            let active = match self.mode {
                Mode::Layered { base, length, .. } => {
                    slice >= base && slice < base.wrapping_add(length)
                }
                Mode::Points { .. } => true,
            };
            let start = slice as usize * self.image_size();
            let pixel = |x: u32, y: u32| {
                let index = start + (y as usize * self.width as usize + x as usize) * bytes;
                &reference[index..index + bytes]
            };
            for y in 0..self.height {
                for x in 0..self.width {
                    let offset = (slice * stride + y * pitch + x * self.bpp) as usize;
                    let actual = &target[offset..offset + bytes];
                    let expected = pixel(x, y);
                    if !active {
                        untouched += usize::from(actual != expected);
                        continue;
                    }
                    covered += 1;
                    let got = channels(self.format, actual);
                    let apple = channels(self.format, expected);
                    if matches!(self.mode, Mode::Points { .. }) {
                        drawn_v3d += usize::from(got[3] > 0.5);
                        drawn_apple += usize::from(apple[3] > 0.5);
                    }
                    if self.matches(got, apple) {
                        continue;
                    }
                    if matches!(self.mode, Mode::Layered { .. }) {
                        if self.on_edge(vertices, x, y) {
                            ties += 1;
                            continue;
                        }
                        // Only lines and points permit a one-pixel neighbor.
                        if self.primitive <= 2
                            && (y.saturating_sub(1)..=(y + 1).min(self.height - 1)).any(|yy| {
                                (x.saturating_sub(1)..=(x + 1).min(self.width - 1)).any(|xx| {
                                    self.matches(got, channels(self.format, pixel(xx, yy)))
                                })
                            })
                        {
                            continue;
                        }
                    }
                    if bad < 3 {
                        let [r, g, b, a] = got;
                        let [rr, rg, rb, ra] = apple;
                        println!(
                            "  {name} slice {slice} ({x},{y}): V3D {r} {g} {b} {a}, Apple {rr} {rg} {rb} {ra}"
                        );
                    }
                    bad += 1;
                }
            }
        }
        match self.mode {
            Mode::Layered { length, .. } => {
                let ok = untouched == 0 && bad <= covered / 400;
                let suffix = if ok { "" } else { " (too many)" };
                println!(
                    "  {name}: {bad} of {covered} pixels in the pass's {length} layers differ ({ties} more within 1/64 pixel of an edge: vertex snapping), {untouched} outside it changed{suffix}"
                );
                ok
            }
            Mode::Points { .. } => {
                println!(
                    "  {name}: {drawn_v3d} pixels drawn on V3D, {drawn_apple} on Apple's GPU, {bad} of {covered} differ"
                );
                bad == 0
            }
        }
    }

    fn execute(&self, run: &mut Run, section: &Section<'_>, raw: &[u8], totals: &mut Totals) {
        let name = format!("{} {}", section.folder, String::from_utf8_lossy(raw));
        let layered = matches!(self.mode, Mode::Layered { .. });
        let bytes = self.image_size() * self.slices as usize;
        let vertices = section
            .file(raw, b".vtx")
            .filter(|v| v.len() == self.count as usize * 48);
        let initial = if layered {
            section.file(raw, b".init").filter(|v| v.len() == bytes)
        } else {
            None
        };
        let reference = section.file(raw, b".out").filter(|v| v.len() == bytes);
        let vsn = CStr::from_bytes_until_nul(&self.vertex).unwrap();
        let fsn = CStr::from_bytes_until_nul(&self.fragment).unwrap();
        let vertex = section.file(vsn.to_bytes(), b".bc");
        let fragment = section.file(fsn.to_bytes(), b".bc");
        let valid = self.complete && (!layered || initial.is_some());
        let (Some(vertices), Some(reference), Some(vs), Some(fs)) =
            (vertices.filter(|_| valid), reference, vertex, fragment)
        else {
            check!(run, false, "{name}: incomplete case");
            return;
        };
        let mut desc = Descriptor::target_fixture(&vs, vsn, fsn, self.format, None);
        desc.split_fragment(&fs);
        match self.mode {
            Mode::Layered { depth, .. } if depth != 0 => desc.state.depth_stencil(252, 0),
            Mode::Points { .. } => desc.topology(u8::from(self.primitive == 0)),
            _ => {}
        }
        let mut error = [0; 512];
        // SAFETY: Both stage names and modules live through translation.
        let pipeline = unsafe { render::Pipeline::create(&desc, &mut error) };
        check!(run, pipeline.is_some(), "{name}: {}", message(&error));
        let (width, height) = (self.width, self.height);
        let pitch = (width * self.bpp).next_multiple_of(64);
        let stride = (pitch * height).next_multiple_of(256);
        let mut image = run
            .buffer(
                stride * self.slices,
                if layered { c"lay_tex" } else { c"pt_tex" },
            )
            .expect("layered target");
        let mut buffer = run
            .buffer(
                vertices.len().next_multiple_of(256) as u32,
                if layered { c"lay_vtx" } else { c"pt_vtx" },
            )
            .expect("layered vertices");
        if let Some(init) = initial {
            for (slice, source) in init.chunks_exact(self.image_size()).enumerate() {
                for (y, row) in source.chunks_exact((width * self.bpp) as usize).enumerate() {
                    image.write_at(slice * stride as usize + y * pitch as usize, row);
                }
            }
        } else {
            image.fill(0x5a);
        }
        buffer.write_at(0, &vertices);
        if let Some(pipeline) = &pipeline {
            let mut pass = Pass::capture(width, height);
            let mut draw = DrawState::new(
                pipeline.raw(),
                width,
                height,
                self.primitive as u8,
                self.count,
            );
            draw.vertex_buffer(0, buffer.binding(0, vertices.len() as u32), 0);
            match self.mode {
                Mode::Layered {
                    base,
                    length,
                    load,
                    depth,
                    instances,
                } => {
                    let (handle, va) = image.address();
                    pass.color_target(
                        0,
                        self.format,
                        (handle, va + base * stride),
                        pitch,
                        load as u8,
                        1,
                    );
                    pass.clear_color(0, [0.1, 0.2, 0.3, 0.4]);
                    pass.layers(length, stride);
                    if depth != 0 {
                        pass.clear_depth(252, 1.);
                    }
                    draw.depth(if depth != 0 { 1 } else { 7 }, depth as u8);
                    draw.instances(instances);
                }
                Mode::Points { viewport } => {
                    pass.color_target(0, self.format, image.address(), pitch, 2, 1);
                    pass.clear_color(0, [0.1, 0.2, 0.3, 0.]);
                    if self.slices > 1 {
                        pass.layers(self.slices, stride);
                    }
                    draw.viewport(viewport);
                }
            }
            // SAFETY: All addressed slices, the vertex range and the
            // pipeline outlive begin, draw and pass completion.
            let result = unsafe {
                render::encode(&pass, &mut error, |pass, error| draw.submit(pass, error))
            };
            check!(run, result.is_some(), "{name}: {}", message(&error));
            totals.ran += usize::from(result.is_some());
            if result.is_some() && run.hardware {
                // SAFETY: Both V3D backends zero new mappings, including
                // slice padding. Active rows were initialized before the
                // completed pass. No submitted job retains a CPU borrow.
                let got = unsafe { image.bytes() };
                if layered {
                    dump(b"lay", raw, b"out", got);
                }
                let ok = self.compare(&name, &vertices, &reference, got, pitch, stride);
                check!(run, ok, "{name}: differs from Apple's GPU");
                totals.matched(run, usize::from(!ok));
            }
        }
        drop(pipeline);
        drop(image);
        drop(buffer);
    }
}

fn refusals(run: &mut Run) -> usize {
    let target = run
        .buffer(64 * 64 * 4 * 2, c"lay_ref")
        .expect("layer refusal");
    let mut refused = 0;
    // mfcs_pass.h checks the native binner limit of 256.
    for (i, (layers, samples)) in [(257, 1), (2, 4)].into_iter().enumerate() {
        let (handle, va) = target.address();
        let mut pass = Pass::color_fixture(handle, va, 70, 16, 128, samples);
        pass.layers(layers, 4096);
        let mut error = [0; 512];
        // SAFETY: Both descriptors retain their source BO. The invalid
        // layer request is checked at begin and never submitted.
        let rejected = unsafe { render::refused(&pass, &mut error) };
        check!(run, rejected, "lay refusal {i}: pass began");
        refused += usize::from(rejected);
    }
    refused
}

pub(super) fn run(run: &mut Run, section: Section<'_>, layered: bool) {
    let label = if layered {
        "layered rendering"
    } else {
        "points"
    };
    let Some(list) = section.list(label) else {
        return;
    };
    let mut totals = Totals::default();
    for raw in lines(&list) {
        totals.cases += 1;
        let case = Case::parse(&section.description(raw), layered);
        case.execute(run, &section, raw, &mut totals);
    }
    if layered {
        let refused = refusals(run);
        let suffix = if run.hardware {
            ""
        } else {
            " (their output is compared with --hw)"
        };
        println!(
            "  layered rendering: {} of {} cases run, {refused}/2 refusals{suffix}",
            totals.ran, totals.cases
        );
        if run.hardware {
            println!(
                "  layered rendering: {} of {} match Apple's GPU",
                totals.same, totals.cases
            );
        }
    } else {
        totals.report(run, label, "Apple's GPU");
    }
}
