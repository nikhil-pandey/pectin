//! Decode-order job queue, format negotiation and serialized HEVC input.
//! Only emit may reenter. The worker can finish pending jobs during a nested
//! decode but cannot emit while waiting for another caller to give up the parser.

#[path = "engine_ffi.rs"]
mod ffi;
#[path = "engine_kernel.rs"]
mod kernel;
#[path = "engine_worker.rs"]
mod worker;

#[cfg(all(not(test), target_arch = "aarch64"))]
pub(crate) use ffi::{available, create, decode, destroy, finish, in_software, parameters, probe};

use crate::engine_client::{ASYNCHRONOUS, HIDDEN, IN_TIME, Info, RESET, Status};
use crate::ffi::engine_samples::{Held, Input, Queued, Snapshot};
use crate::kept::{self, CRA, NONE, RADL, RASL, START};
use crate::kern_v3d::Submission;
pub(crate) use ffi::Engine;
use ffi::{Client, Image, Storage, Token, WorkerId};
use kernel::{Command, Connection, FRAMES, STREAMS, Session};
use pectin_hevc_bitstream::{Decoder, Pace, Picture, Sps, Status as ParserStatus, starts_picture};
use worker::Worker;

const JOBS: usize = 64;
const SPARE: usize = 8;
const QUEUE_LIMIT: usize = 32 << 20;
const LATE_US: u32 = 500_000;
const FALLS: u32 = 4;

#[derive(Clone, Copy)]
struct Format {
    info: Info,
    width: u32,
    height: u32,
    dpb: u32,
    left: u32,
    top: u32,
}

impl Format {
    fn from_sps(s: &Sps) -> Self {
        let width = u32::from(s.width);
        let height = u32::from(s.height);
        let [left, right, top, bottom] = s.crop;
        Self {
            width,
            height,
            left,
            top,
            dpb: u32::from(s.max_dpb),
            info: Info {
                width: width - left - right,
                height: height - top - bottom,
                depth: u32::from(s.depth_luma),
                full_range: u32::from(s.vui.full_range),
            },
        }
    }

    fn changed(&self, session: &Session) -> bool {
        self.width != session.width
            || self.height != session.height
            || self.info.depth != session.depth
            || (self.dpb > session.frames && session.frames < FRAMES as u32)
    }
}

type Result<T> = core::result::Result<T, Status>;

// hvcC permits arrays we do not use. Parse their lengths anyway so a
// truncated array fails at the same point for either decoder.
fn hvcc(data: &[u8], length: &mut u32, mut each: impl FnMut(u8, &[u8]) -> bool) -> Result<()> {
    let (header, mut rest) = data.split_at_checked(23).ok_or(Status::Unsupported)?;
    if header[0] != 1 {
        return Err(Status::Unsupported);
    }
    *length = u32::from(header[21] & 3) + 1;
    if *length == 3 {
        return Err(Status::Unsupported);
    }
    for _ in 0..header[22] {
        let [kind, hi, lo, payload @ ..] = rest else {
            return Err(Status::Unsupported);
        };
        rest = payload;
        for _ in 0..u16::from_be_bytes([*hi, *lo]) {
            let [hi, lo, payload @ ..] = rest else {
                return Err(Status::Unsupported);
            };
            let size = usize::from(u16::from_be_bytes([*hi, *lo]));
            let (nal, tail) = payload.split_at_checked(size).ok_or(Status::Unsupported)?;
            if !each(kind & 63, nal) {
                return Err(Status::Unsupported);
            }
            rest = tail;
        }
    }
    Ok(())
}

fn keep_hvcc(data: &[u8]) -> Result<Snapshot> {
    let mut sets = Snapshot::default();
    hvcc(data, &mut 0, |_, nal| {
        nal.len() < 2 || !base_layer(nal) || sets.add(nal)
    })?;
    Ok(sets)
}

fn base_layer(nal: &[u8]) -> bool {
    nal[0] & 1 == 0 && nal[1] >> 3 == 0
}

fn translate(status: ParserStatus) -> Status {
    use ParserStatus::*;
    match status {
        Ok => Status::Ok,
        Skipped => Status::Leading,
        NeedIrap | MissingReference | NoMotion => Status::NoReference,
        Profile | Level | Chroma | BitDepth | Size | CtbSize | Extension | TilesAndWpp
        | TileCount | SegmentCount => Status::Unsupported,
        _ => Status::Damaged,
    }
}

fn key(k: &Held) -> bool {
    matches!(k.kind(), CRA | START)
}

struct Parser {
    decoder: Decoder,
    command: Command,
}

impl Parser {
    fn feed_hvcc(&mut self, data: &[u8], length: &mut u32) -> Result<()> {
        hvcc(data, length, |kind, nal| {
            !(32..=34).contains(&kind)
                || (nal.len() >= 2
                    && nal[0] >> 1 & 63 == kind
                    && matches!(
                        self.decoder.nal(nal, 0, None),
                        Ok(()) | Err(ParserStatus::Skipped)
                    ))
        })
    }

    fn invalidate(&mut self) {
        for s in &mut self.decoder.sps {
            s.valid = 0;
        }
    }

    fn format(&self, id: usize) -> Option<Format> {
        let p = self.decoder.pps.get(id)?;
        let s = self.decoder.sps.get(p.sps_id as usize)?;
        (p.valid != 0 && s.valid != 0).then(|| Format::from_sps(s))
    }

    fn first_format(&self) -> Option<Format> {
        (0..self.decoder.pps.len()).find_map(|i| self.format(i))
    }

    fn active(&self) -> Format {
        Format::from_sps(&self.decoder.sps[self.decoder.active_sps as usize])
    }

    // The software decoder also needs the visible area when hardware skipped
    // this sample. Read the PPS id from the first usable slice header.
    fn look_up(&self, data: &[u8], length: u32, k: &mut Queued) {
        if k.kind() == NONE {
            return;
        }
        let mut at = 0;
        while let Ok(Some(nal)) = kept::next(data, length, &mut at) {
            let kind = nal[0] >> 1 & 63;
            if kind > 31 || nal.len() < 6 || !base_layer(nal) {
                continue;
            }
            let bit = |i: usize| usize::from(nal[2 + i / 8] >> (7 - i % 8) & 1);
            let start = if (16..=23).contains(&kind) { 2 } else { 1 };
            let zeros = (0..6).take_while(|i| bit(start + i) == 0).count();
            let code = (0..=zeros).fold(0, |n, i| n << 1 | bit(start + zeros + i));
            if let Some(f) = self.format(code.wrapping_sub(1)) {
                let info = f.info;
                k.describe([
                    info.width,
                    info.height,
                    info.depth,
                    info.full_range,
                    f.left,
                    f.top,
                ]);
            }
            return;
        }
    }
}

struct Hardware {
    epoch: u32,
    serial: u64,
    since: u64,
    uses: u32,
    frame: usize,
    stream: usize,
    format: Format,
}

struct Job {
    token: Token,
    status: Status,
    hidden: bool,
    asynchronous: bool,
    sample: Option<Queued>,
    hardware: Option<Hardware>,
    taken: Image,
    hole: bool,
    soft: bool,
    overlap: bool,
}

impl Job {
    fn for_software(&self, epoch: u32) -> bool {
        self.soft || self.overlap || self.hardware.as_ref().is_some_and(|hw| hw.epoch != epoch)
    }
}

struct Feed {
    storage: Storage,
    sets: Snapshot,
    length: u32,
    number: u64,
    shown: u32,
    overlap: bool,
}

// All fields are protected by the mutex. The current feeder and worker take
// their private state out of the queue before releasing the lock.
struct Queue {
    references: usize,
    closing: bool,
    dead: bool,
    feed: Option<Feed>,
    worker: Option<Worker>,
    worker_id: Option<WorkerId>,
    session: Session,
    jobs: [Option<Job>; JOBS],
    head: usize,
    finished: usize,
    count: usize,
    pending: usize,
    uses: [u32; FRAMES],
    busy: [bool; STREAMS],
    bytes: usize,
    soft: bool,
    forever: bool,
    orphans: bool,
    epoch: u32,
    falls: u32,
    good: u32,
    last: u64,
    pace: Pace,
    ready: u64,
}

impl Queue {
    fn create(
        data: &[u8],
        client: &Client,
        software: bool,
    ) -> Result<(Self, Connection, Option<Format>)> {
        let mut storage = Storage::new().ok_or(Status::Unsupported)?;
        let mut length = 0;
        let parsed = storage.feed_hvcc(data, &mut length);
        let (sets, kernel, format) = if software {
            if parsed.is_err() {
                storage.invalidate();
            }
            let sets = keep_hvcc(data)?;
            if !client.wants(&sets, length) {
                return Err(Status::Unsupported);
            }
            (sets, Connection::default(), None)
        } else {
            parsed?;
            let format = storage.first_format().ok_or(Status::Unsupported)?;
            (
                keep_hvcc(data)?,
                Connection::connect().ok_or(Status::Unsupported)?,
                Some(format),
            )
        };
        let feed = Feed {
            storage,
            sets,
            length,
            number: 0,
            shown: 0,
            overlap: false,
        };
        let queue = Self {
            references: 1,
            closing: false,
            dead: false,
            feed: Some(feed),
            worker: Some(Worker::default()),
            worker_id: None,
            session: Session::default(),
            jobs: [const { None }; JOBS],
            head: 0,
            finished: 0,
            count: 0,
            pending: 0,
            uses: [0; FRAMES],
            busy: [false; STREAMS],
            bytes: 0,
            soft: software,
            forever: software,
            orphans: false,
            epoch: 0,
            falls: 0,
            good: 0,
            last: 0,
            pace: Pace::default(),
            ready: 0,
        };
        Ok((queue, kernel, format))
    }

    fn stop(&self) -> Result<()> {
        if self.closing {
            Err(Status::Skipped)
        } else if self.soft {
            Err(Status::TakenOver)
        } else {
            Ok(())
        }
    }

    fn fall(&mut self, client: &Client, reason: Status) {
        self.soft = true;
        self.good = 0;
        self.falls = self.falls.wrapping_add(1);
        self.forever |= self.falls >= FALLS || self.dead;
        let message = if self.forever {
            c"software decoder from now on, reason"
        } else {
            c"software decoder for now, reason"
        };
        client.note(message, reason as i32);
    }

    fn may_return(&mut self, kernel: &Connection) -> bool {
        if !self.forever && self.orphans {
            match self.session.poll(kernel, self.last) {
                kernel::TIMEOUT | kernel::DEAD => {
                    self.dead = true;
                    self.forever = true;
                }
                kernel::DONE | kernel::ERROR => {
                    self.orphans = false;
                    self.uses.fill(0);
                    self.busy.fill(false);
                }
                _ => {}
            }
        }
        !self.forever && !self.orphans
    }

    fn too_much(&mut self, client: &Client, k: &Held, at: i64, flags: u32) -> bool {
        let Some(layers) = k.layers() else {
            return false;
        };
        let f = k.flags();
        if f.kind == NONE || f.broken || self.soft {
            return false;
        }
        let layered = layers > 1;
        let level = if layered {
            f.temporal
        } else {
            u32::from(f.disposable)
        };
        let before = self.pace.highest_layer();
        if at != i64::MIN {
            self.pace.seen(at, level);
        }
        let wanted = self
            .pace
            .wants(level, key(k), !layered || f.joins, flags & IN_TIME != 0);
        if before != self.pace.highest_layer() {
            client.note(
                c"highest layer in time",
                i32::from(self.pace.highest_layer()),
            );
        }
        !wanted
    }

    fn enqueue(&mut self, job: Job) {
        self.bytes += job.sample.as_ref().map_or(0, |k| k.size());
        self.jobs[(self.head + self.finished + self.count) % JOBS] = Some(job);
        self.count += 1;
        self.pending += 1;
    }
}

impl Engine {
    fn parameters(&self, data: &[u8]) -> Status {
        let Ok(sets) = keep_hvcc(data) else {
            return Status::Unsupported;
        };
        if sets.is_empty() {
            return Status::Unsupported;
        }
        let mut q = self.lock();
        while q.feed.is_none() {
            q.wait();
        }
        let mut feed = q.feed.take().unwrap();
        drop(q);
        feed.sets = sets;
        let bad = feed.storage.feed_hvcc(data, &mut feed.length).is_err();
        if bad {
            feed.storage.invalidate();
        }
        let mut q = self.lock();
        if bad {
            q.forever = true;
            if !q.soft {
                q.fall(&self.client, Status::Unsupported);
            }
        }
        q.feed = Some(feed);
        q.notify();
        Status::Ok
    }

    fn decode(&self, data: Option<&[u8]>, token: Token, shown: i64, flags: u32) -> Status {
        let mut q = self.lock();
        if q.closing {
            return Status::Skipped;
        }
        while q.finished + q.count > JOBS - SPARE
            || (q.bytes > QUEUE_LIMIT && q.finished + q.count != 0)
        {
            if !q.on_worker() {
                q.wait();
            } else if q.finished != 0 {
                self.emit_one(&mut q);
            } else {
                self.finish_one(&mut q);
            }
        }
        while q.feed.is_none() {
            if q.on_worker() && q.count != 0 {
                self.finish_one(&mut q);
            } else {
                q.wait();
            }
        }
        let mut feed = q.feed.take().unwrap();
        drop(q);
        let mut job = Job {
            token,
            status: Status::Damaged,
            hidden: flags & HIDDEN != 0,
            asynchronous: flags & ASYNCHRONOUS != 0,
            sample: None,
            hardware: None,
            taken: Image::default(),
            hole: false,
            soft: false,
            overlap: false,
        };
        let result = match data {
            Some(data) => feed.decode(self, data, shown, flags, &mut job),
            None => Err(Status::Damaged),
        };
        let mut q = self.lock();
        let mut status = Status::Ok;
        if let Err(reason) = result {
            if q.closing {
                status = reason;
            } else {
                job.status = reason;
                q.dead |= reason == Status::Dead;
                job.soft = matches!(reason, Status::Dead | Status::Unsupported | Status::Damaged);
                if job.soft {
                    q.fall(&self.client, reason);
                }
                job.soft |=
                    reason == Status::TakenOver || (reason == Status::Leading && feed.overlap);
                q.enqueue(job);
            }
        }
        q.feed = Some(feed);
        q.notify();
        if flags & ASYNCHRONOUS == 0 {
            self.settle(&mut q);
        }
        status
    }
}

#[derive(Default)]
struct Build {
    stream: usize,
    bytes: u32,
    count: u32,
}

impl Feed {
    fn decode(
        &mut self,
        engine: &Engine,
        data: &[u8],
        shown: i64,
        flags: u32,
        job: &mut Job,
    ) -> Result<()> {
        let input = Input::new(data, self.length).ok_or(Status::Damaged)?;
        let mut at = 0;
        while let Ok(Some(nal)) = kept::next(data, self.length, &mut at) {
            if (32..=34).contains(&(nal[0] >> 1 & 63)) && base_layer(nal) {
                self.sets.add(nal);
            }
        }
        self.number = self.number.wrapping_add(1);
        let reset = flags & RESET != 0;
        let k = input.prepare(&self.sets, self.number, reset);
        if !matches!(k.kind(), RASL | RADL | NONE) {
            self.overlap = false;
        }
        let mut q = engine.lock();
        let back = q.soft && key(&k) && q.may_return(&engine.kernel);
        if back {
            q.soft = false;
        }
        let skip = q.too_much(&engine.client, &k, shown, flags);
        drop(q);
        if back {
            self.storage.decoder.resync();
            self.overlap = k.kind() == CRA && !reset;
        }
        job.sample = Some(k);
        let result = self.sample(engine, data, job, skip, reset);
        if back && result.is_ok() {
            engine.client.note(c"hardware again", 0);
        }
        result
    }

    fn outputs(&mut self) {
        while let Some(output) = self.storage.decoder.queue.pop() {
            self.shown |= 1 << output.slot;
        }
    }

    fn collect(&mut self, engine: &Engine) {
        self.outputs();
        let q = engine.lock();
        for (i, uses) in q.uses.iter().enumerate() {
            if self.shown >> i & 1 != 0 && *uses == 0 {
                self.shown &= !(1 << i);
                let _ = self.storage.decoder.queue.release(i as u32);
            }
        }
    }

    fn slice(&mut self, engine: &Engine, nal: &[u8], build: &mut Build) -> Result<()> {
        let first = nal.first_chunk().is_some_and(starts_picture);
        let leading = first && matches!(nal[0] >> 1 & 63, 8 | 9);
        let need_irap = self.storage.decoder.need_irap;
        let sequence_start = self.storage.decoder.sequence_start;
        loop {
            if first {
                self.collect(engine);
            }
            let parser = &mut *self.storage;
            let dpb = leading.then_some(parser.decoder.queue.dpb);
            match parser
                .command
                .slice(&mut parser.decoder, nal, build.bytes, &mut build.count)
            {
                Ok(()) => break,
                Err(ParserStatus::NoSlot) => {
                    self.outputs();
                    if self.shown == 0 {
                        return Err(Status::Damaged);
                    }
                    let mut q = engine.lock();
                    if !q
                        .uses
                        .iter()
                        .enumerate()
                        .any(|(i, n)| self.shown >> i & 1 != 0 && *n == 0)
                    {
                        engine.progress(&mut q);
                    }
                    q.stop()?;
                }
                Err(ParserStatus::MissingReference) if leading && need_irap == 0 => {
                    // A jump the client did not signal. Only this leading picture
                    // is lost. Restore the three fields changed by parser resync.
                    parser.decoder.queue.dpb = dpb.unwrap();
                    parser.decoder.need_irap = need_irap;
                    parser.decoder.sequence_start = sequence_start;
                    return Err(Status::Leading);
                }
                Err(status) => return Err(translate(status)),
            }
        }
        let mut q = engine.lock();
        if first {
            let format = self.storage.active();
            if format.changed(&q.session) {
                engine.settle(&mut q);
                q.session.close(&engine.kernel);
                q.session.open(
                    &engine.kernel,
                    format,
                    &mut self.storage.decoder.config.slots,
                )?;
            }
        }
        q.session.append(build.stream, &mut build.bytes, nal)
    }

    fn sample(
        &mut self,
        engine: &Engine,
        data: &[u8],
        job: &mut Job,
        skip: bool,
        reset: bool,
    ) -> Result<()> {
        let mut q = engine.lock();
        if reset {
            self.storage.decoder.resync();
        }
        let mut build = Build::default();
        while !q.closing && !q.soft && !skip {
            if let Some(stream) = q.busy.iter().position(|busy| !busy) {
                build.stream = stream;
                q.busy[stream] = true;
                break;
            }
            engine.progress(&mut q);
        }
        if q.closing {
            return Err(Status::Skipped);
        }
        let hard = !q.soft && !skip;
        let mut error = q.soft.then_some(Status::TakenOver);
        drop(q);

        let mut building = false;
        let mut picture = None;
        let mut result = Status::Skipped;
        let mut at = 0;
        while let Ok(Some(nal)) = kept::next(data, self.length, &mut at) {
            if !base_layer(nal) {
                continue;
            }
            let kind = nal[0] >> 1 & 63;
            if kind < 32 {
                if error.is_some() || skip {
                    continue;
                }
                if picture.is_some() {
                    error = Some(Status::Damaged);
                    continue;
                }
                match self.slice(engine, nal, &mut build) {
                    Ok(()) => building = true,
                    Err(Status::Leading) => result = Status::Leading,
                    Err(other) => error = Some(other),
                }
            } else if kind <= 37 && kind != 35 {
                let parser = &mut *self.storage;
                if building && error.is_none() {
                    match parser.command.finish(&mut parser.decoder, &mut build.count) {
                        Ok(p) => picture = Some(p),
                        Err(s) => error = Some(translate(s)),
                    }
                    building = false;
                }
                let status = parser.decoder.nal(nal, 0, None);
                if kind <= 34 && !matches!(status, Ok(()) | Err(ParserStatus::Skipped)) {
                    engine.lock().forever = true;
                    let id = kept::identify(nal).map_or(255, |(key, _)| usize::from(key & 255));
                    if kind == 33
                        && let Some(s) = parser.decoder.sps.get_mut(id)
                    {
                        s.valid = 0;
                    }
                    if kind == 34
                        && let Some(p) = parser.decoder.pps.get_mut(id)
                    {
                        p.valid = 0;
                    }
                    error.get_or_insert(Status::Unsupported);
                }
            }
        }
        let k = job.sample.as_mut().unwrap();
        if k.flags().broken {
            error.get_or_insert(Status::Damaged);
        }
        let parser = &mut *self.storage;
        if building && error.is_none() {
            match parser.command.finish(&mut parser.decoder, &mut build.count) {
                Ok(p) => picture = Some(p),
                Err(s) => error = Some(translate(s)),
            }
        }
        parser.look_up(data, self.length, k);
        if error.is_some() {
            parser.decoder.resync();
        } else if let Some(p) = picture {
            self.collect(engine);
            return self.submit(engine, job, &p, &build);
        }
        if hard {
            let mut q = engine.lock();
            if !q.orphans {
                q.busy[build.stream] = false;
            }
        }
        Err(error.unwrap_or(result))
    }

    fn submit(
        &mut self,
        engine: &Engine,
        job: &mut Job,
        picture: &Picture,
        build: &Build,
    ) -> Result<()> {
        let frame = usize::from(picture.slot);
        let mut q = engine.lock();
        let uses = self
            .storage
            .command
            .prepare(&q.session, picture, build.stream, build.bytes);
        q.session.sync(&engine.kernel, build.stream);
        while q.stop().is_ok() && q.uses[frame] != 0 {
            engine.progress(&mut q);
        }
        let mut tries = 0;
        let mut serial = 0;
        let result = loop {
            if let Err(reason) = q.stop() {
                break Err(reason);
            }
            match engine.kernel.submit(&self.storage.command, &mut serial) {
                Submission::Ok => break Ok(()),
                Submission::Busy if q.count != 0 => engine.progress(&mut q),
                Submission::Busy if tries < LATE_US / 5000 => {
                    tries += 1;
                    q.outside(ffi::retry_delay);
                }
                _ => {
                    break Err(if engine.kernel.query().is_some() {
                        Status::Damaged
                    } else {
                        Status::Dead
                    });
                }
            }
        };
        if let Err(reason) = result {
            q.dead |= reason == Status::Dead;
            if !q.orphans {
                q.busy[build.stream] = false;
            }
            return Err(reason);
        }
        q.last = serial;
        for (i, n) in q.uses.iter_mut().enumerate() {
            *n += uses >> i & 1;
        }
        let hardware = Hardware {
            epoch: q.epoch,
            serial,
            since: ffi::now(),
            uses,
            frame,
            stream: build.stream,
            format: self.storage.active(),
        };
        let overlap = self.overlap && job.sample.as_ref().is_some_and(|k| k.kind() == CRA);
        q.enqueue(Job {
            token: core::mem::take(&mut job.token),
            asynchronous: job.asynchronous,
            status: if picture.shown != 0 {
                Status::Ok
            } else {
                Status::Skipped
            },
            hidden: job.hidden || picture.shown == 0,
            sample: job.sample.take(),
            hardware: Some(hardware),
            taken: Image::default(),
            soft: false,
            hole: false,
            overlap,
        });
        q.notify();
        Ok(())
    }
}
