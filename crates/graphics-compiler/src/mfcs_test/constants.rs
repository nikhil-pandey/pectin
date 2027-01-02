//! Named and indexed function constants recovered from Apple captures.
use super::{Error, Run, message, path, read, render};
use crate::pass::creation::Descriptor as Pass;
use crate::pass_ffi::DrawState;
use crate::render::Constants;
use crate::render_ffi::Descriptor;
use core::ffi::{CStr, c_char, c_int};
use core::mem::MaybeUninit;
use pectin_graphics_air::compiler::resolve_constants;

// SAFETY: Every caller passes a terminated capture record, a constant
// format and writable typed destinations for all conversion specifiers.
unsafe extern "C" {
    pub(super) fn sscanf(text: *const c_char, format: *const c_char, ...) -> c_int;
}

// Match each fixed-size fgets call, including a retained newline and
// separate reads of overlong lines. Scanning stops at the first NUL.
pub(super) fn records<const N: usize>(data: &[u8]) -> impl Iterator<Item = std::ffi::CString> {
    data.split_inclusive(|&b| b == b'\n')
        .flat_map(|line| line.chunks(N - 1))
        .map(|line| std::ffi::CString::new(line.split(|&b| b == 0).next().unwrap()).unwrap())
}

pub(super) struct Value {
    pub(super) name: Vec<u8>,
    index: i32,
    data_type: u32,
    bytes: Vec<u8>,
}

impl Value {
    pub(super) fn parse(record: &CStr) -> Option<Self> {
        let mut name = [0u8; 64];
        let mut hex = [0u8; 64];
        let (mut index, mut data_type) = (u32::MAX, 0u32);
        // SAFETY: The two 64-byte arrays hold %63s plus NUL. Every %u
        // has a distinct u32 output. The record stays live during parsing.
        unsafe {
            if sscanf(
                record.as_ptr(),
                c"const %63s %u %63s".as_ptr(),
                name.as_mut_ptr().cast::<c_char>(),
                &raw mut data_type,
                hex.as_mut_ptr().cast::<c_char>(),
            ) != 3
            {
                name[0] = 0;
                if sscanf(
                    record.as_ptr(),
                    c"iconst %u %u %63s".as_ptr(),
                    &raw mut index,
                    &raw mut data_type,
                    hex.as_mut_ptr().cast::<c_char>(),
                ) != 3
                {
                    return None;
                }
            }
        }
        Some(Self::new(&name, index as i32, data_type, &hex))
    }

    pub(super) fn new(name: &[u8; 64], index: i32, data_type: u32, hex: &[u8; 64]) -> Self {
        let name = CStr::from_bytes_until_nul(name)
            .unwrap()
            .to_bytes()
            .to_vec();
        let input = CStr::from_bytes_until_nul(hex).unwrap();
        let mut bytes = Vec::new();
        for offset in (0..input.to_bytes().len() / 2).take(16) {
            let mut value = 0u32;
            // SAFETY: This suffix of a terminated string has at least two
            // bytes. %2x writes exactly one unsigned int on success.
            if unsafe {
                sscanf(
                    input.as_ptr().add(offset * 2),
                    c"%2x".as_ptr(),
                    &raw mut value,
                )
            } != 1
            {
                break;
            }
            bytes.push(value as u8);
        }
        Self {
            name,
            index,
            data_type,
            bytes,
        }
    }
}

pub(super) fn resolve<'a>(
    code: &[u8],
    values: impl Iterator<Item = &'a Value>,
    error: &mut [u8],
) -> Option<Constants> {
    let mut rows = [[MaybeUninit::uninit(); 16]; 128];
    let inputs = values.map(|v| (v.name.as_slice(), v.index, v.data_type, v.bytes.as_slice()));
    let set = resolve_constants(code, inputs, &mut rows, error)?;
    Some(Constants::capture(set, rows))
}

/// # Safety
/// Keep both modules, names and constant tables in desc live until return.
unsafe fn render_capture(
    run: &mut Run,
    name: &str,
    desc: &Descriptor,
    file: &CStr,
    error: &mut Error,
) {
    // SAFETY: Both stage descriptors borrow the live AIR and constant
    // tables retained by the calling capture through this draw.
    let pipeline = unsafe { render::Pipeline::create(desc, error) };
    check!(run, pipeline.is_some(), "{name}: {}", message(error));
    let Some(pipeline) = pipeline else { return };
    let mut target = run
        .buffer(64 * 256, c"rpfc_rt")
        .expect("constant render target");
    target.fill(0);
    let (handle, va) = target.address();
    let mut pass = Pass::color_fixture(handle, va, 70, 64, 256, 0);
    pass.load_color(1);
    let draw = DrawState::new(pipeline.raw(), 64, 64, 4, 4);
    // SAFETY: The pipeline, BO, viewport and draw state remain live
    // from begin through the sole draw and either abort or end.
    let good =
        unsafe { render::encode(&pass, error, |pass, err| draw.submit(pass, err)) }.is_some();
    check!(run, good, "{name}: draw: {}", message(error));
    if good && run.hardware {
        let reference = read(file);
        let (mut bad, mut worst) = (0, 0);
        let complete = reference.as_ref().is_some_and(|r| r.len() == 64 * 256);
        if complete {
            // SAFETY: Zeroed before dispatch and idle after pass end.
            let bytes = unsafe { target.bytes() };
            for (i, (&got, &expected)) in bytes.iter().zip(reference.as_ref().unwrap()).enumerate()
            {
                let error = got.abs_diff(expected);
                worst = worst.max(error);
                if error > 2 {
                    if bad < 4 {
                        println!(
                            "  {name} ({},{}).{}: V3D {got}, Apple {expected}",
                            (i / 4) % 64,
                            i / 256,
                            i % 4
                        );
                    }
                    bad += 1;
                }
            }
        }
        check!(
            run,
            complete && bad == 0,
            "{name}: {bad} bytes differ from Apple's GPU (worst {worst})"
        );
        // The original summary counts a present reference with no differing
        // bytes separately from the length assertion above.
        if reference.is_some() && bad == 0 {
            println!("  {name}: matches Apple's GPU (worst {worst})");
            run.passed += 1;
        }
    }
    target.retain();
}

pub(super) fn run(run: &mut Run, dir: &CStr) {
    let vertex = read(&path::<1100>(dir, b"rpfc/rpfc_vert.bc"));
    let fragment = read(&path::<1100>(dir, b"rpfc/rpfc_frag.bc"));
    let (Some(vertex), Some(fragment)) = (vertex, fragment) else {
        println!(
            "  (skipping render pipeline function constants: no {}/rpfc)",
            dir.to_string_lossy()
        );
        return;
    };
    for name in ["rpfc_a", "rpfc_b", "rpfc_c"] {
        let file = |suffix: &[u8]| path::<1100>(dir, &[b"rpfc/", name.as_bytes(), suffix].concat());
        let filename = file(b".txt");
        let data = read(&filename).unwrap_or_default();
        let values: Vec<_> = records::<256>(&data)
            .filter_map(|s| Value::parse(&s))
            .take(16)
            .collect();
        check!(
            run,
            !values.is_empty(),
            "{name}: no constants in {}",
            filename.to_string_lossy()
        );
        if values.is_empty() {
            continue;
        }
        let mut error = [0; 512];
        if name == "rpfc_a" {
            let less = values.iter().filter(|v| v.name != b"fc_tint");
            let result = resolve(&fragment, less, &mut error);
            check!(
                run,
                result.is_none() && message(&error).contains("fc_tint"),
                "{name}: a missing required constant is not reported ({})",
                message(&error)
            );
        }
        let Some(vs) = resolve(&vertex, values.iter(), &mut error) else {
            check!(run, false, "{name} vertex: {}", message(&error));
            continue;
        };
        let Some(fs) = resolve(&fragment, values.iter(), &mut error) else {
            check!(run, false, "{name} fragment: {}", message(&error));
            continue;
        };
        let [a, b] = *vs.raw().0;
        check!(
            run,
            a == 1 << 3 && b == 0,
            "{name}: vertex constants {a:x} {b:x}"
        );
        let mut desc = Descriptor::target_fixture(&vertex, c"rpfc_vert", c"rpfc_frag", 70, None);
        desc.split_fragment(&fragment);
        desc.constant_tables(&vs, &fs);
        // SAFETY: Both modules, static names and resolved constant tables
        // stay live here until the pipeline has been destroyed.
        unsafe { render_capture(run, name, &desc, &file(b".ref"), &mut error) };
    }
}
