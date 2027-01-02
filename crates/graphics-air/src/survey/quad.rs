//! WindowServer's textured quad and the MFAP payload read by pectin-gpu-test.
use super::{Context, File, Log, Path, Shader, Varyings, Write, io, path, translate};
use pectin_graphics_v3d::diagnostic::{BGRA8_UNORM, Draw, Pipeline};
use std::string::String;

fn serialize(
    filename: &Path,
    vs: &Shader<'_>,
    fs: &Shader<'_>,
    components: [u8; 2],
) -> io::Result<()> {
    let vertex = vs.serialize();
    let fragment = fs.serialize();
    let mut file = File::create(filename)?;
    let (Some(vertex), Some(fragment)) = (vertex, fragment) else {
        return Err(io::ErrorKind::OutOfMemory.into());
    };
    let vs_size = vertex.len() as u32;
    let fs_size = fragment.len() as u32;
    file.write_all(b"MFAP")?;
    file.write_all(&1u32.to_le_bytes())?;
    file.write_all(&[components[0], components[1], 0, 0])?;
    file.write_all(&vs_size.to_le_bytes())?;
    file.write_all(&fs_size.to_le_bytes())?;
    file.write_all(&vertex)?;
    file.write_all(&fragment)?;
    std::println!(
        "air_pipeline.bin: SimpleVertex {vs_size} + SimpleTextureFragment {fs_size} bytes of serialized NIR"
    );
    Ok(())
}

fn draw(
    device: &Context,
    pipe: &Pipeline<'_>,
    output: &Path,
    failures: &mut u32,
) -> io::Result<()> {
    let [w, h] = [1920, 1080];
    let oom = || io::Error::from(io::ErrorKind::OutOfMemory);
    let framebuffer = device.raster(c"framebuffer", w, h).ok_or_else(oom)?;
    let texture = device
        .tiled(c"texture", 64, 64, BGRA8_UNORM)
        .ok_or_else(oom)?;
    let mut matrix = device.buffer(c"mvp", 4096 / 4).ok_or_else(oom)?;
    matrix.floats(&[
        1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
    ]);
    let vertices = [
        -1., 1., 0., 0., 1., 1., 1., 0., -1., -1., 0., 1., 1., 1., 1., 0., 1., -1., 1., 1., -1.,
        -1., 0., 1.,
    ];
    let mut buffer = device.buffer(c"vertices", vertices.len()).ok_or_else(oom)?;
    buffer.floats(&vertices);
    let mut draw = Draw::quad(pipe, &buffer, [w, h]);
    draw.texture = Some(&texture);
    draw.linear = true;
    draw.uniform = Some(&matrix);
    let job = match super::abi::encode(device, &framebuffer, draw) {
        Ok(job) => job,
        Err(step) => {
            check!(failures, false, "{step}");
            return Ok(());
        }
    };
    let [errors, bcl, rcl, gtl, draws] =
        Log::create(&path(output, b"air_validate.txt", b""))?.validate(&job);
    std::println!(
        "AIR quad job validate: {errors} error(s); BCL {bcl} packets, RCL {rcl}, tile list {gtl}, {draws} draw(s)"
    );
    check!(
        failures,
        errors == 0 && draws == 1,
        "AIR quad job validation (see air_validate.txt)"
    );
    check!(
        failures,
        job.references(&matrix),
        "the mvp constant buffer must be referenced by the job"
    );
    Log::create(&path(output, b"air_quad.clif", b""))?.dump(&job);
    Ok(())
}

pub(super) fn run(
    device: &Context,
    dir: &Path,
    output: &Path,
    failures: &mut u32,
) -> io::Result<bool> {
    let mut varyings = Varyings::default();
    let vertex = translate(device, dir, b"SimpleVertex", None, &mut varyings);
    if let Err(error) = &vertex {
        check!(
            failures,
            false,
            "SimpleVertex: {}",
            String::from_utf8_lossy(error)
        );
    }
    let fragment = translate(device, dir, b"SimpleTextureFragment", None, &mut varyings);
    if let Err(error) = &fragment {
        check!(
            failures,
            false,
            "SimpleTextureFragment: {}",
            String::from_utf8_lossy(error)
        );
    }
    let (Ok((vs, vi)), Ok((fs, fi))) = (vertex, fragment) else {
        return Ok(false);
    };
    let components = [vi.vertex_input_components[0], vi.vertex_input_components[1]];
    check!(
        failures,
        vi.vertex_input_mask == 3 && components == [2, 2],
        "SimpleVertex inputs"
    );
    check!(
        failures,
        vi.buffer_mask == 1 << 1 && vi.buffer_size[1] == 64,
        "SimpleVertex mvp buffer(1)"
    );
    check!(
        failures,
        fi.texture_mask == 1 && fi.sampler_mask == 1 && fi.render_target_mask == 1,
        "SimpleTextureFragment bindings"
    );
    check!(
        failures,
        varyings.count() == 1,
        "one varying shared by name"
    );

    let log = Log::create(&path(output, b"air_simple_pipeline.txt", b""))?;
    log.append(b"== NIR from AIR: SimpleVertex ==\n");
    vs.print(&log);
    log.append(b"\n== NIR from AIR: SimpleTextureFragment ==\n");
    fs.print(&log);
    let filename = path(output, b"air_pipeline.bin", b"");
    check!(
        failures,
        serialize(&filename, &vs, &fs, components).is_ok(),
        "write {}",
        filename.display()
    );
    let Some(pipe) = vs.pair(fs, &components, &log) else {
        check!(failures, false, "pipeline compile from AIR");
        return Ok(false);
    };
    for (index, heading) in [
        b"\n== coordinate shader ==\n".as_slice(),
        b"\n== vertex shader ==\n",
        b"\n== fragment shader ==\n",
    ]
    .iter()
    .enumerate()
    {
        log.append(heading);
        log.disassemble(&pipe, index);
    }
    drop(log);
    let [cs, vs, fs] = pipe.counts;
    std::println!("SimpleVertex+SimpleTextureFragment: cs {cs}, vs {vs}, fs {fs} QPU instructions");
    draw(device, &pipe, output, failures)?;
    Ok(true)
}
