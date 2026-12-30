//! The private program and prepared-NIR stores share a directory, but have
//! separate digest domains. Writers never expose partial files. Compilers
//! share the in-memory entries and wait for an in-flight compile of a key.

use super::files::{self, Directory, File, Metadata};
use super::mesa::{Log, Program, digest};
use super::sys::{self, Array, Bytes, Heap, Published, Storage};
use super::{Key, Stage};
use core::ffi::CStr;
use core::sync::atomic::{AtomicBool, Ordering};

pub(super) type Digest = [u8; 32];
const PROGRAM: &[u8; 8] = b"MFV3DSC1";
const AIR: &[u8; 8] = b"WS-NIR-1";
const AIR_LIMIT: usize = 9 << 20;
const HEADER: usize = 88;
const PATH: usize = 1024;
const HEX: usize = 64;
static WRITE_BEHIND: AtomicBool = AtomicBool::new(false);

pub(super) fn write_behind() {
    WRITE_BEHIND.store(true, Ordering::Relaxed);
}

pub(super) fn is_entry(name: &[u8]) -> bool {
    name.len() == HEX && name.iter().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub(super) fn user_path(path: &mut [u8; PATH]) -> Option<&CStr> {
    let n = files::user_cache(path);
    if !(2..=PATH).contains(&n) || path[0] != b'/' {
        return None;
    }
    let used = n - 1 - usize::from(path[n - 2] == b'/');
    const LEAF: &[u8] = b"/io.github.cosmo.pectin.driver.Metal\0";
    let end = used + LEAF.len();
    if end + 96 > PATH {
        return None;
    }
    path[used..end].copy_from_slice(LEAF);
    CStr::from_bytes_with_nul(&path[..end]).ok()
}

fn path(dir: &CStr, key: &Digest) -> [u8; PATH] {
    const DIGITS: &[u8] = b"0123456789abcdef";
    let mut out = [0; PATH];
    let prefix = dir.to_bytes().iter().copied().chain(core::iter::once(b'/'));
    let hex = key
        .iter()
        .flat_map(|&b| [DIGITS[usize::from(b >> 4)], DIGITS[usize::from(b & 15)]]);
    for (dst, byte) in out[..PATH - 1].iter_mut().zip(prefix.chain(hex)) {
        *dst = byte;
    }
    out
}

#[derive(Copy, Clone)]
struct TrimFile {
    name: [u8; HEX + 1],
    metadata: Metadata,
}

fn trim(dir: &CStr, limit: u64, log: Option<Log>) {
    let Some(mut directory) = Directory::open(dir) else {
        return;
    };
    let now = sys::now();
    let mut files = Array::new();
    let mut total = 0u64;
    while let Some((entry, metadata)) = directory.next() {
        let bytes = entry.to_bytes();
        if is_entry(bytes) {
            let mut name = [0; HEX + 1];
            name[..HEX].copy_from_slice(bytes);
            if !files.push(TrimFile { name, metadata }) {
                break;
            }
            total = total.wrapping_add(metadata.size);
        } else if bytes.len() > HEX + 4
            && bytes[HEX] == b'.'
            && bytes.ends_with(b".tmp")
            && now.saturating_sub(metadata.seconds) > 600
            && let Some(copy) = Bytes::copy(entry.to_bytes_with_nul())
            && let Ok(name) = CStr::from_bytes_with_nul(&copy)
        {
            directory.unlink(name);
        }
    }
    if limit == 0 || total <= limit {
        return;
    }
    let files = files.items();
    files.sort_unstable_by_key(|f| (f.metadata.seconds, f.metadata.nanos, f.name));
    let mut removed = 0;
    for file in files {
        if total <= limit / 4 * 3 {
            break;
        }
        if let Ok(name) = CStr::from_bytes_with_nul(&file.name)
            && directory.unlink(name)
        {
            total = total.wrapping_sub(file.metadata.size);
            removed += 1;
        }
    }
    if let Some(log) = log {
        log.trimmed(dir, limit, removed, total);
    }
}

// mf_cache_header contains no padding. Use native-endian words as in the
// original format. All lengths are checked before reading a payload.
#[derive(Clone, Copy, Default)]
pub(super) struct Layout {
    pub stage: u32,
    pub code: u32,
    pub program: u32,
    pub uniforms: u32,
}

impl Layout {
    pub fn len(self) -> usize {
        self.code as usize + self.program as usize + self.uniforms as usize * 8
    }
}

fn read(path: &[u8; PATH], key: &Digest, stage: Option<Stage>) -> Option<(Layout, Bytes, File)> {
    let file = File::open(CStr::from_bytes_until_nul(path).ok()?)?;
    let mut h = [0; HEADER];
    if file.size < HEADER as u64 || !file.read(&mut h, 0) || h[8..40] != *key {
        return None;
    }
    let word = |i: usize| u32::from_ne_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]);
    let mut layout = Layout {
        code: word(44),
        ..Layout::default()
    };
    if let Some(stage) = stage {
        layout.stage = word(40);
        layout.program = word(48);
        layout.uniforms = word(52);
        if &h[..8] != PROGRAM
            || layout.stage != stage.mesa_stage() as u32
            || layout.program != stage.program_size()
            || layout.code == 0
            || layout.code > 16 << 20
            || !layout.code.is_multiple_of(8)
            || layout.uniforms > 1 << 20
        {
            return None;
        }
    } else if &h[..8] != AIR || !(1..=AIR_LIMIT).contains(&(layout.code as usize)) {
        return None;
    }
    if file.size != (HEADER + layout.len()) as u64 {
        return None;
    }
    let mut bytes = Bytes::new(layout.len())?;
    if !file.read(&mut bytes, HEADER) || h[56..] != digest(&[&bytes]) {
        return None;
    }
    if stage.is_none() {
        file.touch();
    }
    Some((layout, bytes, file))
}

pub(super) struct Write {
    path: [u8; PATH],
    header: [u8; HEADER],
    data: Bytes,
}

impl Write {
    pub fn perform(&self, cache: &Cache, log: Option<Log>) -> bool {
        cache.store(&self.path, &self.header, &self.data, log)
    }
}

struct Entry {
    key: Digest,
    layout: Layout,
    data: Bytes,
    next: Option<Heap<Entry>>,
}

struct Pending {
    key: Digest,
    next: Option<Heap<Pending>>,
}

#[derive(Default)]
pub(super) struct State {
    entries: Option<Heap<Entry>>,
    pending: Option<Heap<Pending>>,
    directory: Option<Bytes>,
    written: u64,
    trimmed: bool,
    trimming: bool,
}

impl Drop for State {
    fn drop(&mut self) {
        // Avoid recursion on a process-lifetime shader list.
        while let Some(mut entry) = self.entries.take() {
            self.entries = entry.next.take();
        }
    }
}

impl State {
    fn directory(&self) -> Option<Bytes> {
        Bytes::copy(self.directory.as_deref()?)
    }

    fn memory(&self, key: &Digest, stage: Stage) -> Option<Program> {
        let mut entry = self.entries.as_deref();
        while let Some(current) = entry {
            if current.key == *key {
                return Program::restore(stage, current.layout, &current.data);
            }
            entry = current.next.as_deref();
        }
        None
    }

    fn claim(&mut self, key: Digest) -> Option<bool> {
        let mut current = self.pending.as_deref();
        while let Some(item) = current {
            if item.key == key {
                return None;
            }
            current = item.next.as_deref();
        }
        let Ok(mut item) = Heap::new(Pending { key, next: None }) else {
            return Some(false);
        };
        item.next = self.pending.take();
        self.pending = Some(item);
        Some(true)
    }

    fn finish(&mut self, key: &Digest) {
        let mut head = &mut self.pending;
        while let Some(mut pending) = head.take() {
            if pending.key == *key {
                *head = pending.next.take();
                break;
            }
            *head = Some(pending);
            if let Some(node) = head {
                head = &mut node.next;
            }
        }
    }
}

pub(super) struct Cache {
    pub storage: Storage,
    build: Option<[u8; 16]>,
    limit: u64,
}

impl Cache {
    pub fn new() -> Option<Self> {
        Some(Self {
            storage: Storage::new()?,
            build: sys::image_uuid(),
            limit: sys::cache_limit(),
        })
    }

    fn locked<T>(&self, mut action: impl FnMut(&mut State) -> T) -> T {
        self.storage.until(|state| Some(action(state)))
    }

    pub fn set_directory(&self, dir: &CStr) -> bool {
        if dir.is_empty() || self.build.is_none() || !files::private_directory(dir, true) {
            return false;
        }
        let Some(copy) = Bytes::copy(dir.to_bytes_with_nul()) else {
            return false;
        };
        let mut directory = Some(copy);
        self.locked(|s| s.directory = directory.take());
        true
    }

    pub fn has_id(&self) -> bool {
        self.build.is_some()
    }

    pub fn configured(&self) -> bool {
        self.build.is_some() && self.locked(|s| s.directory.is_some())
    }

    fn store(
        &self,
        path: &[u8; PATH],
        header: &[u8; HEADER],
        data: &[u8],
        log: Option<Log>,
    ) -> bool {
        let Ok(path) = CStr::from_bytes_until_nul(path) else {
            return false;
        };
        if !File::write(path, header, data) {
            return false;
        }
        let dir = self.locked(|s| {
            s.written = s.written.wrapping_add((HEADER + data.len()) as u64);
            if self.limit == 0 || s.trimming || (s.trimmed && s.written <= self.limit / 8) {
                return None;
            }
            let dir = s.directory()?;
            s.trimming = true;
            s.written = 0;
            Some(dir)
        });
        if let Some(dir) = dir {
            if let Ok(dir) = CStr::from_bytes_with_nul(&dir) {
                trim(dir, self.limit, log);
            }
            self.locked(|s| {
                s.trimming = false;
                s.trimmed = true;
            });
        }
        true
    }

    pub fn key(
        &self,
        stage: Stage,
        info: &[u8],
        debug: u32,
        key: &Key,
        nir: &[u8],
    ) -> Option<Digest> {
        Some(digest(&[
            PROGRAM,
            self.build.as_ref()?,
            info,
            &debug.to_ne_bytes(),
            &stage.mesa_stage().to_ne_bytes(),
            &(stage as i32).to_ne_bytes(),
            key.bytes(),
            nir,
        ]))
    }

    fn air_path(&self, info: &[u8], input: &Digest) -> Option<(Digest, [u8; PATH])> {
        let key = digest(&[AIR, self.build.as_ref()?, info, input]);
        let copy = self.locked(|s| s.directory())?;
        let dir = CStr::from_bytes_with_nul(&copy).ok()?;
        if dir.count_bytes() + HEX + 2 >= PATH || !files::private_directory(dir, false) {
            return None;
        }
        Some((key, path(dir, &key)))
    }

    pub fn air_read(&self, info: &[u8], input: &Digest) -> Option<Bytes> {
        let (key, path) = self.air_path(info, input)?;
        Some(read(&path, &key, None)?.1)
    }

    pub fn lookup(&self, stage: Stage, key: Digest) -> (Option<Program>, bool) {
        let (program, claimed, dir) = self.storage.until(|state| {
            if let Some(found) = state.memory(&key, stage) {
                return Some((Some(found), false, None));
            }
            Some((None, state.claim(key)?, state.directory()))
        });
        if program.is_some() {
            return (program, claimed);
        }
        let loaded = dir.and_then(|dir| {
            let path = path(CStr::from_bytes_with_nul(&dir).ok()?, &key);
            let (layout, bytes, file) = read(&path, &key, Some(stage))?;
            let program = Program::restore(stage, layout, &bytes)?;
            file.touch();
            Some(program)
        });
        (loaded, claimed)
    }

    pub fn finish(&self, key: &Digest) {
        self.locked(|s| s.finish(key));
        self.storage.notify();
    }
}

impl Published<'_> {
    fn write(
        &self,
        path: [u8; PATH],
        key: Digest,
        layout: Layout,
        data: &[u8],
        log: Option<Log>,
    ) -> bool {
        let mut header = [0; HEADER];
        header[..8].copy_from_slice(if layout.program == 0 { AIR } else { PROGRAM });
        header[8..40].copy_from_slice(&key);
        header[40..44].copy_from_slice(&layout.stage.to_ne_bytes());
        header[44..48].copy_from_slice(&layout.code.to_ne_bytes());
        header[48..52].copy_from_slice(&layout.program.to_ne_bytes());
        header[52..56].copy_from_slice(&layout.uniforms.to_ne_bytes());
        header[56..].copy_from_slice(&digest(&[data]));
        if WRITE_BEHIND.load(Ordering::Relaxed)
            && let Some(copy) = Bytes::copy(data)
            && self.enqueue(Write {
                path,
                header,
                data: copy,
            })
        {
            return true;
        }
        self.store(&path, &header, data, log)
    }

    pub fn air_write(&self, info: &[u8], input: &Digest, data: &[u8]) {
        if let Some((key, path)) = self.air_path(info, input)
            && (1..=AIR_LIMIT).contains(&data.len())
        {
            let layout = Layout {
                code: data.len() as u32,
                ..Layout::default()
            };
            self.write(path, key, layout, data, None);
        }
    }

    pub fn insert(
        &self,
        key: Digest,
        program: &Program,
        persist: bool,
        log: Option<Log>,
    ) -> Option<bool> {
        let layout = program.layout();
        let mut entry = program.pack().and_then(|data| {
            Heap::new(Entry {
                key,
                layout,
                data,
                next: None,
            })
            .ok()
        });
        let dir = self.locked(|state| {
            if let Some(mut new) = entry.take() {
                new.next = state.entries.take();
                state.entries = Some(new);
            }
            if persist { state.directory() } else { None }
        })?;
        let dir = CStr::from_bytes_with_nul(&dir).ok()?;
        Some(
            program
                .pack()
                .is_some_and(|data| self.write(path(dir, &key), key, layout, &data, log)),
        )
    }
}
