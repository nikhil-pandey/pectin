//! --ci-replay encodes WindowServer's CoreImage captures in recorded order.
//! Binding changes survive pipeline switches and are cleared only by "end".
use super::super::{now_us, records, sscanf};
use super::{Binding, Bindings, CStr, Compute, Run, message, path, read, texture::Image};
use crate::compiler::BUFFERS;
use crate::texture::{SLOTS, Sampler};
use core::ffi::{c_char, c_int};
use std::ffi::{CString, OsStr};
use std::os::unix::ffi::OsStrExt;

const MAX_TEXTURES: usize = 256;
const MAX_PIPELINES: usize = 128;

struct Pipeline {
    name: CString,
    compute: Compute,
}

struct Sequence {
    images: Vec<Option<Image>>,
    pipelines: Vec<Option<Pipeline>>,
    tried: [bool; MAX_PIPELINES],
    uploads: Vec<[u8; 4096]>,
    bindings: Bindings,
    current: Option<usize>,
    destination: Option<usize>,
    test: [u8; 128],
    failed: bool,
    failures: u32,
    tests: u32,
    passed: u32,
    dispatches: u32,
    encoded: u32,
}

fn hex(c: u8) -> u8 {
    match c {
        b'a'.. => c - b'a' + 10,
        b'A'.. => c - b'A' + 10,
        _ => c.wrapping_sub(b'0'),
    }
}

// The original ls and grep pipeline selected the first matching pNNN_
// AIR module. The prefix and extension are ASCII, names are native bytes.
fn module(dir: &CStr, slot: usize) -> Option<(CString, CString)> {
    let prefix = format!("p{slot:03}_");
    let mut file = std::fs::read_dir(OsStr::from_bytes(dir.to_bytes()))
        .ok()?
        .map_while(Result::ok)
        .map(|entry| entry.file_name())
        .filter(|file| {
            let name = file.as_bytes();
            name.starts_with(prefix.as_bytes()) && name.ends_with(b".bc")
        })
        .min()?
        .as_bytes()
        .to_vec();
    file.truncate(255);
    let mut name = file[prefix.len()..file.len() - 3].to_vec();
    name.truncate(159);
    Some((path::<1200>(dir, &file), CString::new(name).unwrap()))
}

impl Sequence {
    fn new() -> Self {
        Self {
            images: (0..MAX_TEXTURES).map(|_| None).collect(),
            pipelines: (0..MAX_PIPELINES).map(|_| None).collect(),
            tried: [false; MAX_PIPELINES],
            uploads: vec![[0; 4096]; BUFFERS],
            bindings: Bindings::empty(),
            current: None,
            destination: None,
            test: [0; 128],
            failed: false,
            failures: 0,
            tests: 0,
            passed: 0,
            dispatches: 0,
            encoded: 0,
        }
    }

    fn name(&self) -> std::borrow::Cow<'_, str> {
        CStr::from_bytes_until_nul(&self.test)
            .unwrap()
            .to_string_lossy()
    }

    fn texture(&mut self, run: &Run, dir: &CStr, line: &CStr) {
        let [mut slot, mut width, mut height, mut format] = [0i32; 4];
        let mut role = [0u8; 16];
        // SAFETY: Four int outputs and a char[16] hold the full record.
        let fields = unsafe {
            sscanf(
                line.as_ptr(),
                c"tex %d %d %d %d role=%15s".as_ptr(),
                &raw mut slot,
                &raw mut width,
                &raw mut height,
                &raw mut format,
                role.as_mut_ptr().cast::<c_char>(),
            )
        };
        let slot = slot as usize;
        if fields != 5 || slot >= MAX_TEXTURES {
            return;
        }
        let mut image = Image::new(run, width as u32, height as u32, format as u32);
        match CStr::from_bytes_until_nul(&role).unwrap().to_bytes() {
            b"dst" => self.destination = Some(slot),
            b"src" => {
                let row = width as usize * 4;
                if let Some(pixels) = read(&path::<1200>(dir, b"src.raw"))
                    .filter(|v| v.len() >= row * height as usize)
                {
                    for y in 0..height as usize {
                        image.write_row(y, &pixels[y * row..(y + 1) * row]);
                    }
                }
            }
            _ => {}
        }
        if let Some(old) = self.images[slot].replace(image) {
            old.retain();
        }
    }

    fn pipeline(&mut self, dir: &CStr, slot: usize) {
        if slot >= MAX_PIPELINES {
            println!("  {}: pipeline the capture could not identify", self.name());
            self.failed = true;
            self.current = None;
            return;
        }
        self.current = Some(slot);
        if core::mem::replace(&mut self.tried[slot], true) {
            return;
        }
        let Some((file, name)) = module(dir, slot) else {
            return;
        };
        let code = read(&file);
        let mut error = [0; 512];
        let begin = now_us();
        let compute = code
            .as_ref()
            .and_then(|air| Compute::create(&name, air, &mut error));
        let elapsed = now_us().wrapping_sub(begin) / 1000;
        if let Some(compute) = compute {
            println!(
                "  p{slot:03} {}: created ({elapsed} ms)",
                name.to_string_lossy()
            );
            self.pipelines[slot] = Some(Pipeline { name, compute });
        } else {
            println!(
                "  p{slot:03} {}: FAILED: {} ({elapsed} ms)",
                name.to_string_lossy(),
                message(&error)
            );
            self.failures += 1;
        }
    }

    fn sampler(&mut self, line: &CStr) {
        let [
            mut slot,
            mut min,
            mut mag,
            mut s,
            mut t,
            mut norm,
            mut border,
        ] = [0i32; 7];
        // SAFETY: Seven disjoint i32 slots match the signed conversions.
        let fields = unsafe {
            sscanf(
                line.as_ptr(),
                c"setsamp %d min=%d mag=%d s=%d t=%d norm=%d border=%d".as_ptr(),
                &raw mut slot,
                &raw mut min,
                &raw mut mag,
                &raw mut s,
                &raw mut t,
                &raw mut norm,
                &raw mut border,
            )
        };
        if fields == 7 && (slot as usize) < SLOTS {
            self.bindings.set_sampler(
                slot as usize,
                Sampler::replay([min, mag, s, t, norm, border]),
            );
        }
    }

    fn upload(&mut self, line: &CStr) {
        let [mut slot, mut size, mut offset] = [0i32; 3];
        // SAFETY: Both %d outputs and the %n byte offset are native int.
        let fields = unsafe {
            sscanf(
                line.as_ptr(),
                c"%*s %d %d %n".as_ptr(),
                &raw mut slot,
                &raw mut size,
                &raw mut offset,
            )
        };
        let (slot, size) = (slot as usize, size as usize);
        if fields < 2 || slot >= BUFFERS || size > 4096 {
            return;
        }
        let bytes = &mut self.uploads[slot];
        let input = &line.to_bytes()[offset as usize..];
        for (output, &[high, low]) in bytes[..size].iter_mut().zip(input.as_chunks::<2>().0) {
            *output = (hex(high) << 4) | hex(low);
        }
        // The slot's old tail stays in place when a record supplies fewer
        // bytes than advertised. Its storage is never resized or moved.
        self.bindings
            .set_buffer(slot, Binding::upload(bytes.as_ptr().cast(), size as u32));
    }

    fn dispatch(&mut self, line: &CStr) {
        let [mut gx, mut gy, mut gz, mut tx, mut ty, mut tz] = [0u32; 6];
        // SAFETY: After skipping the keyword each %u receives a u32.
        let fields = unsafe {
            sscanf(
                line.as_ptr(),
                c"%*s %u %u %u %u %u %u".as_ptr(),
                &raw mut gx,
                &raw mut gy,
                &raw mut gz,
                &raw mut tx,
                &raw mut ty,
                &raw mut tz,
            )
        };
        if fields != 6 {
            return;
        }
        self.dispatches += 1;
        let Some((slot, pipeline)) = self
            .current
            .and_then(|slot| self.pipelines[slot].as_ref().map(|p| (slot, p)))
        else {
            self.failed = true;
            return;
        };
        let threads = line.to_bytes().starts_with(b"dispatcht ");
        let mut error = [0; 512];
        // SAFETY: The fixed upload table, retained textures and pipeline
        // cannot move or be rebound until the synchronous request finishes.
        let ok = unsafe {
            pipeline.compute.capture(
                &self.bindings,
                [gx, gy, gz],
                [tx, ty, tz],
                threads,
                &mut error,
            )
        };
        if ok {
            self.encoded += 1;
        } else {
            println!(
                "  {}: dispatch of p{slot:03} {} FAILED: {}",
                self.name(),
                pipeline.name.to_string_lossy(),
                message(&error)
            );
            self.failed = true;
            self.failures += 1;
        }
    }

    fn result(&mut self, run: &Run, dir: &CStr, reference: &[u8]) {
        if run.hardware
            && !self.failed
            && let Some(slot) = self.destination
        {
            let image = self.images[slot].as_ref().unwrap();
            let basename = reference.rsplit(|&b| b == b'/').next().unwrap();
            let filename = path::<1200>(dir, basename);
            let row = image.width as usize * 4;
            let pixels = image.width * image.height;
            if let Some(apple) = read(&filename).filter(|v| v.len() >= row * image.height as usize)
            {
                let (mut worst, mut sum, mut bad) = (0, 0., 0);
                for y in 0..image.height as usize {
                    let start = y * image.pitch as usize;
                    let got = &image.bytes()[start..start + row];
                    for (&a, &b) in got.iter().zip(&apple[y * row..]) {
                        let d = a.abs_diff(b);
                        worst = worst.max(d);
                        sum += f64::from(d);
                        bad += u32::from(d > 3);
                    }
                }
                println!(
                    "  {}: vs Apple max {worst} mean {:.3}, {bad} bytes off by > 3",
                    self.name(),
                    sum / (pixels as f64 * 4.)
                );
                self.failed = bad > pixels / 1000;
            } else {
                println!(
                    "  {}: no reference {}",
                    self.name(),
                    filename.to_string_lossy()
                );
            }
        }
        let status = if self.failed {
            "FAILED"
        } else if run.hardware {
            "ok"
        } else {
            "encoded"
        };
        println!("  {}: {status}", self.name());
        self.passed += u32::from(!self.failed);
    }

    fn record(&mut self, run: &Run, dir: &CStr, line: &CStr) {
        let bytes = line.to_bytes();
        if bytes.starts_with(b"tex") {
            self.texture(run, dir, line);
        } else if bytes.starts_with(b"test") {
            // SAFETY: The 128-byte test label can hold 127 bytes and NUL.
            if unsafe {
                sscanf(
                    line.as_ptr(),
                    c"test %127[^\n]".as_ptr(),
                    self.test.as_mut_ptr().cast::<c_char>(),
                )
            } == 1
            {
                self.failed = false;
                self.tests += 1;
            }
        } else if bytes.starts_with(b"pso") {
            let mut slot = 0i32;
            // SAFETY: Supply a single signed integer destination.
            if unsafe { sscanf(line.as_ptr(), c"pso %d".as_ptr(), &raw mut slot) } == 1 {
                self.pipeline(dir, slot as usize);
            }
        } else if bytes.starts_with(b"settex") {
            let (mut slot, mut image) = (0i32, 0i32);
            // SAFETY: Both %d conversions write to separate signed integers.
            let fields = unsafe {
                sscanf(
                    line.as_ptr(),
                    c"settex %d %d".as_ptr(),
                    &raw mut slot,
                    &raw mut image,
                )
            };
            if fields == 2 && (slot as usize) < SLOTS {
                let texture = self
                    .images
                    .get(image as usize)
                    .and_then(Option::as_ref)
                    .map(Image::binding)
                    .unwrap_or_default();
                self.bindings.set_texture(slot as usize, texture);
            }
        } else if bytes.starts_with(b"setsamp ") {
            self.sampler(line);
        } else if bytes.starts_with(b"setbytes ") || bytes.starts_with(b"setbuf ") {
            self.upload(line);
        } else if bytes.starts_with(b"dispatch") {
            self.dispatch(line);
        } else if bytes == b"end" {
            self.bindings = Bindings::empty();
            self.current = None;
        } else if let Some(reference) = bytes.strip_prefix(b"result ") {
            self.result(run, dir, reference);
        }
    }
}

pub(in crate::mfcs_test) fn replay(run: &Run, dir: &CStr) -> c_int {
    let filename = path::<1200>(dir, b"capture.txt");
    let Some(data) = read(&filename) else {
        println!("FAIL: cannot read {}", filename.to_string_lossy());
        return 1;
    };
    let mut sequence = Sequence::new();
    for mut record in records::<20000>(&data) {
        if record.to_bytes().ends_with(b"\n") {
            let mut bytes = record.into_bytes();
            bytes.pop();
            record = CString::new(bytes).unwrap();
        }
        sequence.record(run, dir, &record);
    }
    for image in sequence.images.into_iter().flatten() {
        image.retain();
    }
    for pipeline in sequence.pipelines.into_iter().flatten() {
        drop(pipeline);
    }
    let Sequence {
        tests,
        passed,
        dispatches,
        encoded,
        failures,
        ..
    } = sequence;
    let ok = passed == tests && failures == 0;
    let status = if ok { "PASSED" } else { "FAILED" };
    println!(
        "{status}: {passed} of {tests} CoreImage tests, {encoded} of {dispatches} dispatches, {failures} failure(s)"
    );
    c_int::from(!ok)
}
