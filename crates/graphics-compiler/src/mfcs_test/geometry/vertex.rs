//! Fixed and dynamic vertex strides, private arrays and non-finite math.
//! Compare floating-point results as complete pixels so NaN payloads and
//! signed zeros remain observable.
use super::*;
use std::ffi::CString;

// SAFETY: The native renderer records the last attribute stride while
// assembling the draw. Only the synchronous probe reads it here.
unsafe extern "C" {
    fn mfrp_debug_last_vb_stride() -> u32;
}

pub(super) fn strides(run: &mut Run, section: Section<'_>) {
    let label = "vertex strides";
    let Some(list) = section.list(label) else {
        return;
    };
    let vertex = section.file(b"vst_vs", b".bc");
    let fragment = section.file(b"vst_fs", b".bc");
    let mut totals = Totals::default();
    if let (Some(vs), Some(fs)) = (vertex, fragment) {
        for raw in lines(&list) {
            totals.cases += 1;
            let name = format!("vst {}", String::from_utf8_lossy(raw));
            let data = section.description(raw);
            let [
                mut width,
                mut height,
                mut count,
                mut record,
                mut layout,
                mut stride,
            ] = [0u32; 6];
            // SAFETY: The six unsigned conversions have individual u32
            // destinations and the input has a trailing NUL.
            let fields = unsafe {
                sscanf(
                    data.as_ptr().cast(),
                    c"%u %u %u %u %u %u".as_ptr(),
                    &raw mut width,
                    &raw mut height,
                    &raw mut count,
                    &raw mut record,
                    &raw mut layout,
                    &raw mut stride,
                )
            };
            let vertices = section
                .file(raw, b".vtx")
                .filter(|v| v.len() == count as usize * record as usize);
            let reference = section
                .file(raw, b".out")
                .filter(|v| v.len() == width as usize * height as usize * 4);
            let complete = fields == 6
                && width != 0
                && height != 0
                && count != 0
                && record != 0
                && vertices.is_some()
                && reference.is_some();
            check!(run, complete, "{name}: incomplete case");
            if !complete {
                continue;
            }
            let vertices = vertices.unwrap();
            let mut desc = Descriptor::target_fixture(&vs, c"vst_vs", c"vst_fs", 70, None);
            desc.split_fragment(&fs);
            desc.state
                .vertex_fixture(if layout == 0 { u32::MAX } else { layout }, [29, 31], 8);
            let mut error = [0; 512];
            // SAFETY: The two AIR modules and static names remain live.
            let pipeline = unsafe { render::Pipeline::create(&desc, &mut error) };
            check!(run, pipeline.is_some(), "{name}: {}", message(&error));
            let Some(pipeline) = pipeline else { continue };
            let pitch = (width * 4).next_multiple_of(64);
            let mut target = run
                .buffer(pitch * height, c"vst_tex")
                .expect("stride target");
            let mut buffer = run
                .buffer(vertices.len().next_multiple_of(256) as u32, c"vst_vtx")
                .expect("stride input");
            target.fill(0x5a);
            buffer.write_at(0, &vertices);
            let mut pass = Pass::capture(width, height);
            pass.color_target(0, 70, target.address(), pitch, 2, 1);
            pass.clear_color(0, [0.1, 0.2, 0.3, 0.]);
            let mut draw = DrawState::new(pipeline.raw(), width, height, 3, count);
            draw.vertex_buffer(0, buffer.binding(0, vertices.len() as u32), stride);
            draw.depth(0, 0);
            // SAFETY: The original descriptor and both buffers stay live.
            // Query the native attribute record before ending the pass.
            let result = unsafe {
                render::encode(&pass, &mut error, |pass, error| {
                    let ok = draw.submit(pass, error);
                    let want = if layout == 0 { stride } else { layout };
                    let used = mfrp_debug_last_vb_stride();
                    check!(
                        run,
                        !ok || used == want,
                        "{name}: attribute record stride {used} (want {want})"
                    );
                    ok
                })
            };
            check!(run, result.is_some(), "{name}: {}", message(&error));
            totals.ran += usize::from(result.is_some());
            if result.is_some() && run.hardware {
                // SAFETY: The entire target was filled before the pass.
                let got = unsafe { target.bytes() };
                let bad = rgba_difference(
                    &name,
                    "Apple",
                    got,
                    &reference.unwrap(),
                    width,
                    pitch,
                    |_, _| false,
                );
                println!("  {name}: {bad} of {} pixels differ", width * height);
                check!(run, bad == 0, "{name}: differs from Apple's GPU");
                totals.matched(run, bad);
            }
            drop(target);
            drop(buffer);
            drop(pipeline);
        }
    } else {
        check!(run, false, "vst: no vst_vs.bc / vst_fs.bc");
    }
    totals.report(run, label, "Apple's GPU");
}

fn rgba32(bytes: &[u8; 16]) -> [f32; 4] {
    let words = bytes.as_chunks::<4>().0;
    core::array::from_fn(|i| f32::from_ne_bytes(words[i]))
}

pub(super) fn points(run: &mut Run, section: Section<'_>, label: &str) {
    let Some(list) = section.list(label) else {
        return;
    };
    let sec = section.folder;
    let fragment = section.file(sec.as_bytes(), b"_fs.bc");
    let constants = section.file(b"q", b".bin");
    check!(
        run,
        fragment.is_some() && constants.as_ref().is_some_and(|q| q.len() == 128),
        "{sec}: no {sec}_fs.bc / q.bin"
    );
    let mut totals = Totals::default();
    if let (Some(fs), Some(q)) = (fragment, constants) {
        let fragment_name = CString::new(format!("{sec}_fs")).unwrap();
        for raw in lines(&list) {
            totals.cases += 1;
            let name = format!("{sec} {}", String::from_utf8_lossy(raw));
            let data = section.description(raw);
            let (mut primitive, mut count) = (0u32, 0u32);
            // SAFETY: Both %u outputs are u32 and the input is terminated.
            let fields = unsafe {
                sscanf(
                    data.as_ptr().cast(),
                    c"%u %u".as_ptr(),
                    &raw mut primitive,
                    &raw mut count,
                )
            };
            let reference = section
                .file(raw, b".out")
                .filter(|v| v.len() == 16 * 16 * 16);
            let vertex = section.file(raw, b".bc");
            let complete = fields == 2 && count != 0 && reference.is_some() && vertex.is_some();
            check!(run, complete, "{name}: incomplete case");
            if !complete {
                continue;
            }
            let vertex = vertex.unwrap();
            let vertex_name = CString::new(raw).unwrap();
            let mut desc =
                Descriptor::target_fixture(&vertex, &vertex_name, &fragment_name, 125, None);
            desc.split_fragment(&fs);
            desc.topology(u8::from(primitive == 0));
            let mut error = [0; 512];
            // SAFETY: The two names and AIR modules outlive translation.
            let pipeline = unsafe { render::Pipeline::create(&desc, &mut error) };
            check!(run, pipeline.is_some(), "{name}: {}", message(&error));
            let mut target = run.buffer(16 * 256, c"points_tex").expect("point target");
            let mut buffer = run.buffer(256, c"points_q").expect("point input");
            target.fill(0x5a);
            buffer.write_at(0, &q);
            if let Some(pipeline) = &pipeline {
                let (handle, va) = target.address();
                let mut pass = Pass::color_fixture(handle, va, 125, 16, 256, 0);
                pass.clear_color(0, [0.1, 0.2, 0.3, 0.]);
                let mut draw = DrawState::new(pipeline.raw(), 16, 16, primitive as u8, count);
                draw.vertex_buffer(0, buffer.binding(0, q.len() as u32), 0);
                // SAFETY: The two BOs and pipeline outlive the whole pass.
                let result = unsafe {
                    render::encode(&pass, &mut error, |pass, error| draw.submit(pass, error))
                };
                check!(run, result.is_some(), "{name}: {}", message(&error));
                totals.ran += usize::from(result.is_some());
                if result.is_some() && run.hardware {
                    // SAFETY: Initialization covered the full idle target.
                    let got = unsafe { target.bytes() };
                    let mut bad = 0;
                    for (i, (actual, apple)) in got
                        .as_chunks::<16>()
                        .0
                        .iter()
                        .zip(reference.unwrap().as_chunks::<16>().0)
                        .enumerate()
                    {
                        if actual != apple {
                            if bad < 3 {
                                let [r, g, b, a] = rgba32(actual);
                                let [rr, rg, rb, ra] = rgba32(apple);
                                println!(
                                    "  {name} ({},{}): V3D {r} {g} {b} {a}, Apple {rr} {rg} {rb} {ra}",
                                    i % 16,
                                    i / 16
                                );
                            }
                            bad += 1;
                        }
                    }
                    println!("  {name}: {bad} of 256 pixels differ");
                    check!(run, bad == 0, "{name}: differs from Apple's GPU");
                    totals.matched(run, bad);
                }
            }
            drop(pipeline);
            drop(target);
            drop(buffer);
        }
    }
    totals.report(run, label, "Apple's GPU");
}
