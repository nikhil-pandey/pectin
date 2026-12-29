//! Fixed program layout and pin checks from graphics/metal/shaders/link.py at d265c71.
#![forbid(unsafe_code)]

use crate::nir::Program;
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Error, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::process::{self, Command, Stdio};

const RENDER: [&str; 3] = ["coordinate", "vertex", "fragment"];
const CAPACITY: usize = 64 * 1024;

type Pins = BTreeMap<String, String>;

pub(crate) fn manifest(text: &str) -> io::Result<Pins> {
    let mut pins = Pins::new();
    for line in text.lines() {
        let mut fields = line.split_whitespace();
        let (Some(checksum), Some(name), None) = (fields.next(), fields.next(), fields.next())
        else {
            return Err(Error::other("expected a checksum and shader name"));
        };
        // The compiler's built-in names are ASCII identifiers.
        if name.as_bytes()[0].is_ascii_digit()
            || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
            || pins.insert(name.to_owned(), checksum.to_owned()).is_some()
        {
            return Err(Error::other(format!(
                "invalid shader name in manifest: {name}"
            )));
        }
    }
    Ok(pins)
}

// The Mesa, LLVM and TF-A builds already require shasum. Send exactly one
// compact JSON object on stdin, with no trailing newline or program name.
fn digest(record: &str) -> io::Result<String> {
    let mut child = Command::new("/usr/bin/shasum")
        .args(["-a", "256"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let sent = child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(record.as_bytes());
    let output = child.wait_with_output()?;
    sent?;
    if !output.status.success() {
        return Err(Error::other(format!(
            "shasum failed with {}",
            output.status
        )));
    }
    let text = str::from_utf8(&output.stdout).map_err(Error::other)?;
    let hash = text.split_ascii_whitespace().next().unwrap_or_default();
    if hash.len() != 64 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(Error::other("invalid SHA-256 output"));
    }
    Ok(hash.to_string())
}

pub(crate) struct Record {
    name: String,
    code: Vec<String>,
    uniforms: Vec<(u32, u32)>,
    state: [u32; 16],
}

fn numbers(values: &[u32], separator: &str) -> String {
    values
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(separator)
}

impl Record {
    pub(crate) fn new(name: String, program: &Program) -> Self {
        let mut code: Vec<_> = program
            .words()
            .iter()
            .map(|word| format!("{word:016x}"))
            .collect();
        // The prefetch word belongs to the pinned code. Only the two extra
        // guard words and alignment gaps use the shorter spelling in the header.
        code.push("0000000000000000".into());
        Self {
            name,
            code,
            uniforms: program.uniforms().collect(),
            state: *program.state(),
        }
    }

    fn arrays(&self) -> [String; 3] {
        let code = self
            .code
            .iter()
            .map(|word| format!(r#""{word}""#))
            .collect::<Vec<_>>()
            .join(",");
        let uniforms = self
            .uniforms
            .iter()
            .map(|(kind, value)| format!("[{kind},{value}]"))
            .collect::<Vec<_>>()
            .join(",");
        [code, uniforms, numbers(&self.state, ",")]
    }

    fn verify(&self, pins: &mut Pins) -> io::Result<()> {
        let name = &self.name;
        let expected = pins
            .remove(name)
            .ok_or_else(|| Error::other(format!("duplicate or unknown program {name}")))?;
        let [code, uniforms, state] = self.arrays();
        // json.dumps(sort_keys=True, separators=(",", ":")) in the reference.
        let json = format!(r#"{{"code":[{code}],"state":[{state}],"uniforms":[{uniforms}]}}"#);
        if digest(&json)? != expected {
            return Err(Error::other(format!(
                "{name} changed its QPU instructions, bindings or pipeline state"
            )));
        }
        Ok(())
    }

    fn emit(&self, out: &mut impl Write, role: &str) -> io::Result<()> {
        let name = &self.name;
        let [code, uniforms, state] = self.arrays();
        write!(
            out,
            r#","{role}":{{"name":"{name}","code":[{code}],"uniforms":[{uniforms}],"state":[{state}]}}"#
        )
    }
}

// A typed group cannot omit a stage or contain an unexpected one. Both
// production and the comparison stream consume the same ordered records.
pub(crate) enum Group {
    Pipeline(&'static str, Box<[Record; 3]>),
    Kernel(&'static str, Record),
}

impl Group {
    pub(crate) fn emit(&self, out: &mut impl Write) -> io::Result<()> {
        match self {
            Self::Pipeline(name, stages) => {
                write!(out, r#"{{"pipeline":"{name}""#)?;
                for (role, stage) in RENDER.iter().zip(stages.iter()) {
                    stage.emit(out, role)?;
                }
            }
            Self::Kernel(name, stage) => {
                write!(out, r#"{{"kernel":"{name}""#)?;
                stage.emit(out, "compute")?;
            }
        }
        writeln!(out, "}}")
    }
}

#[derive(Default)]
struct Image {
    words: Vec<String>,
    uploads: Vec<(u32, u32)>,
    uniforms: Vec<(u32, u32)>,
    pipelines: Vec<(&'static str, [String; 3])>,
    kernels: Vec<(&'static str, String)>,
}

fn label<T>(kind: &str, name: &str, entries: &[(&str, T)]) -> io::Result<()> {
    if entries.iter().any(|(existing, _)| *existing == name)
        || !name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        || !name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
    {
        return Err(Error::other(format!("duplicate or invalid {kind} {name}")));
    }
    Ok(())
}

impl Image {
    fn place(&mut self, record: Record, pins: &mut Pins) -> io::Result<String> {
        record.verify(pins)?;
        let Record {
            code,
            uniforms,
            state,
            ..
        } = record;
        if state.iter().any(|&value| value > 255) {
            return Err(Error::other("state does not fit the program descriptor"));
        }
        // Align to eight instructions and include both speculative fetches
        // in the upload. No upload spans the gap between programs.
        let start = self.words.len().next_multiple_of(8);
        let count = code.len() + 2;
        if start + count > CAPACITY / 8 {
            return Err(Error::other("fixed programs exceed the resident buffer"));
        }
        self.words.resize(start, "0".into());
        self.words.extend(code);
        self.words.extend(["0".into(), "0".into()]);
        self.uploads.push((start as u32, count as u32));

        let first = self.uniforms.len();
        let length = uniforms.len();
        self.uniforms.extend(uniforms);
        if self.uniforms.len() > u16::MAX as usize {
            return Err(Error::other("uniform table exceeds its index range"));
        }
        let values = numbers(&state[..12], ", ");
        let attributes = numbers(&state[12..], ", ");
        Ok(format!(
            "{{{}, {first}, {length}, {values}, {{{attributes}}}}}",
            8 * start
        ))
    }

    fn link(&mut self, group: Group, pins: &mut Pins) -> io::Result<()> {
        match group {
            Group::Pipeline(name, stages) => {
                label("pipeline", name, &self.pipelines)?;
                let [coord, vertex, fragment] = *stages;
                let fields = [
                    self.place(coord, pins)?,
                    self.place(vertex, pins)?,
                    self.place(fragment, pins)?,
                ];
                self.pipelines.push((name, fields));
            }
            Group::Kernel(name, stage) => {
                label("kernel", name, &self.kernels)?;
                let fields = self.place(stage, pins)?;
                self.kernels.push((name, fields));
            }
        }
        Ok(())
    }

    fn header(&self, out: &mut impl Write) -> io::Result<()> {
        writeln!(out, "#pragma once")?;
        writeln!(out, "static const uint64_t pectin_code[] = {{")?;
        for row in self.words.chunks(4) {
            write!(out, "   ")?;
            for word in row {
                write!(out, " 0x{word}ULL,")?;
            }
            writeln!(out)?;
        }
        writeln!(out, "}};")?;
        for (kind, name, pairs) in [
            ("Upload", "uploads", &self.uploads),
            ("Uniform", "bindings", &self.uniforms),
        ] {
            writeln!(out, "static const Pectin{kind} pectin_{name}[] = {{")?;
            for (a, b) in pairs {
                writeln!(out, "    {{{a}, {b}}},")?;
            }
            writeln!(out, "}};")?;
        }
        writeln!(out, "enum {{")?;
        for (name, _) in &self.pipelines {
            writeln!(out, "    PECTIN_{},", name.to_ascii_uppercase())?;
        }
        writeln!(out, "    PECTIN_PIPELINE_COUNT")?;
        writeln!(out, "}};")?;
        writeln!(
            out,
            "static const PectinPipeline pectin_pipelines[PECTIN_PIPELINE_COUNT] = {{"
        )?;
        for (name, stages) in &self.pipelines {
            writeln!(out, "    [PECTIN_{}] = {{", name.to_ascii_uppercase())?;
            for (role, fields) in RENDER.iter().zip(stages) {
                writeln!(out, "        .{role} = {fields},")?;
            }
            writeln!(out, "    }},")?;
        }
        writeln!(out, "}};")?;
        for (name, fields) in &self.kernels {
            writeln!(out, "static const PectinProgram pectin_{name} = {fields};")?;
        }
        Ok(())
    }
}

pub(crate) fn publish(groups: Vec<Group>, mut pins: Pins, target: &Path) -> io::Result<()> {
    let total = pins.len();
    let mut image = Image::default();
    for group in groups {
        image.link(group, &mut pins)?;
    }
    if !pins.is_empty() {
        return Err(Error::other(
            "fixed shader names do not agree with the manifest",
        ));
    }
    let mut header = Vec::new();
    image.header(&mut header)?;
    let parent = target
        .parent()
        .ok_or_else(|| Error::other("missing output directory"))?;
    let mut attempt = 0_u64;
    let (temporary, mut file) = loop {
        let path = parent.join(format!(".pectin-programs.{}.{attempt}", process::id()));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
        {
            Ok(file) => break (path, file),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => attempt += 1,
            Err(error) => return Err(error),
        }
    };
    // File::drop cannot report delayed write errors. Check before replacement.
    let written = file.write_all(&header).and_then(|()| file.sync_data());
    drop(file);
    if let Err(error) = written.and_then(|()| fs::rename(&temporary, target)) {
        let _ = fs::remove_file(temporary);
        return Err(error);
    }
    writeln!(
        io::stdout().lock(),
        "V3D compiled and verified {total} programs, {} resident bytes",
        image.words.len() * 8
    )
}
