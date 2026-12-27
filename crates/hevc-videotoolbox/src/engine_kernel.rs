//! Caller side of kern.h. One connection per engine and one set of buffers
//! per coded format. CLOSE precedes unmapping even on a partial open.
#![allow(
    unsafe_code,
    reason = "Own the client, its DMA mappings and packed submission storage"
)]

use super::{Format, Status};
use crate::kern_ffi::{self as api, Buffer, Caps, Client, Job, Open};
use crate::kern_v3d::{Submission, VERSION};
use core::mem::{MaybeUninit, offset_of, size_of};
use pectin_hevc_decoder::{Decoder, Fifo, Picture, Status as ParserStatus};

pub(super) const FRAMES: usize = 20;
pub(super) const STREAMS: usize = 4;
const FIFO: usize = 8192;
const BASE: u64 = 0x10000;
pub(super) const PENDING: u32 = 0;
pub(super) const DONE: u32 = 1;
pub(super) const ERROR: u32 = 2;
pub(super) const TIMEOUT: u32 = 3;
pub(super) const DEAD: u32 = 4;

#[repr(C)]
#[derive(Default)]
struct Sizes {
    columns: u32,
    column_height: u32,
    luma_pitch: u32,
    chroma_offset: u32,
    output: u32,
    scratch: [u32; 5],
    bitstream: u32,
}

// SAFETY: hevcfe.h and tests/hevc/commands_layout.c define these 11 words.
unsafe extern "C" {
    fn hfe_sizes(width: u32, height: u32, depth: u32, out: &mut Sizes) -> u32;
}

// Start the header four bytes into the allocation. The FIFO is then both
// naturally aligned for the decoder and adjacent to byte 123 of mh_job.
#[repr(C)]
pub(super) struct Command {
    alignment: u32,
    job: Job,
    entries: [MaybeUninit<u64>; FIFO],
}

const _: () = {
    assert!(size_of::<Sizes>() == 44 && offset_of!(Sizes, bitstream) == 40);
    assert!(offset_of!(Command, entries) - offset_of!(Command, job) == 124);
};

impl Command {
    fn fifo<'a>(&'a mut self, count: &'a mut u32) -> Fifo<'a> {
        Fifo {
            entries: &mut self.entries,
            count,
        }
    }

    pub fn slice(
        &mut self,
        decoder: &mut Decoder,
        nal: &[u8],
        bytes: u32,
        count: &mut u32,
    ) -> Result<(), ParserStatus> {
        decoder.nal(nal, BASE + u64::from(bytes), Some(&mut self.fifo(count)))
    }

    pub fn finish(
        &mut self,
        decoder: &mut Decoder,
        count: &mut u32,
    ) -> Result<Picture, ParserStatus> {
        decoder.finish(&mut self.fifo(count))
    }

    pub fn prepare(&mut self, session: &Session, p: &Picture, stream: usize, bytes: u32) -> u32 {
        self.job = Job {
            version: VERSION,
            session: session.id,
            bitstream: stream as u32,
            bitstream_bytes: bytes,
            fifo_entries: p.commands,
            poc: p.poc,
            config2: p.config2,
            segments: p.segments,
            ref_long: p.ref_long,
            frame: p.slot,
            write_motion: p.write_motion,
            has_collocated: p.has_collocated,
            collocated: p.collocated,
            ref_count: p.ref_count,
            log2_ctb: p.log2_ctb,
            ..Job::default()
        };
        let mut uses = 1 << p.slot;
        for i in 0..usize::from(p.ref_count) {
            self.job.ref_frame[i] = p.ref_slot[i];
            self.job.ref_poc[i] = p.ref_poc[i];
            uses |= 1 << p.ref_slot[i];
        }
        uses
    }
}

#[derive(Default)]
pub(super) struct Connection {
    client: Client,
    limits: Caps,
}

impl Connection {
    pub fn connect() -> Option<Self> {
        let mut out = MaybeUninit::uninit();
        // SAFETY: Exclusive output. Success initializes a client we own until drop.
        if !unsafe { api::mhk_connect(&mut out) } {
            return None;
        }
        let mut conn = Self {
            // SAFETY: The successful open wrote the entire client.
            client: unsafe { out.assume_init() },
            limits: Caps::default(),
        };
        conn.limits = conn.query()?;
        Some(conn)
    }

    pub fn query(&self) -> Option<Caps> {
        let mut out = MaybeUninit::uninit();
        // SAFETY: This connection stays open and the query writes one complete reply.
        unsafe { api::mhk_query(&self.client, &mut out).then(|| out.assume_init()) }
    }

    fn create(&self, size: u32) -> Option<Buffer> {
        let mut out = MaybeUninit::uninit();
        // SAFETY: The result remains owned by this session until close. The API
        // releases partial mappings on failure and initializes the slot on success.
        unsafe { api::mhk_create(&self.client, size as usize, &mut out).then(|| out.assume_init()) }
    }

    pub fn submit(&self, command: &Command, serial: &mut u64) -> Submission {
        if command.job.fifo_entries as usize > FIFO {
            return Submission::Failed;
        }
        // SAFETY: Pointer provenance covers the header and all FIFO words. The
        // command starts zeroed and the decoder writes every submitted entry.
        // The engine reserves the bitstream and all frames until completion.
        unsafe { api::mhk_submit(&self.client, &raw const command.job, serial) }
    }

    pub fn wait(&self, id: u32, serial: u64, micros: u32) -> u32 {
        // SAFETY: A pending job prevents session replacement during the wait.
        // The zero-time poll for abandoned jobs runs under the queue lock.
        unsafe { api::mhk_wait(&self.client, id, serial, micros, None) }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // SAFETY: The last engine owner has released every mapping and session.
        unsafe { api::mhk_disconnect(&mut self.client) }
    }
}

#[derive(Default)]
pub(super) struct Session {
    pub id: u32,
    open: bool,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub frames: u32,
    sizes: Sizes,
    frame: [Buffer; FRAMES],
    streams: [Buffer; STREAMS],
}

impl Session {
    pub fn close(&mut self, conn: &Connection) {
        if self.open {
            // SAFETY: No pending CPU users after drain. The kernel pins buffers
            // for abandoned jobs through their actual completion (hevc_uapi.h).
            unsafe { api::mhk_close(&conn.client, self.id) };
        }
        self.open = false;
        self.width = 0;
        self.frames = 0;
        for buffer in self.frame.iter_mut().chain(&mut self.streams) {
            // SAFETY: Each mapping belongs to this connection or is still empty.
            unsafe { api::mhk_destroy(&conn.client, buffer) };
        }
    }

    fn allocate(&mut self, conn: &Connection, mut open: Open) -> Option<u32> {
        for i in 0..open.frames as usize {
            self.frame[i] = conn.create(self.sizes.output)?;
            open.frame_bo[i] = self.frame[i].handle;
        }
        for i in 0..STREAMS {
            self.streams[i] = conn.create(self.sizes.bitstream)?;
            open.bitstream_bo[i] = self.streams[i].handle;
        }
        let mut id = MaybeUninit::uninit();
        // SAFETY: The descriptor names the buffers just allocated on this
        // client. On success our session owns all of them through close.
        unsafe { api::mhk_open(&conn.client, &open, &mut id).then(|| id.assume_init()) }
    }

    pub fn open(
        &mut self,
        conn: &Connection,
        format: Format,
        slots: &mut u32,
    ) -> Result<(), Status> {
        let (width, height, depth) = (format.width, format.height, format.info.depth);
        let c = &conn.limits;
        if width > c.max_width || height > c.max_height || width * height > c.max_luma || depth > c.max_depth
            // SAFETY: The validated coded dimensions and the exclusive output
            // match the hfe_sizes declaration in hevcfe.h.
            || unsafe { hfe_sizes(width, height, depth, &mut self.sizes) } != 0
        {
            return Err(Status::Unsupported);
        }
        // A slot in use can have a high index, even if the DPB has shrunk.
        let frames = (format.dpb + 3).max(*slots).min(FRAMES as u32);
        let open = Open {
            version: VERSION,
            width,
            height,
            depth,
            frames,
            bitstreams: STREAMS as u32,
            ..Open::default()
        };
        let Some(id) = self.allocate(conn, open) else {
            self.close(conn);
            return Err(Status::Unsupported);
        };
        self.id = id;
        self.open = true;
        self.frames = frames;
        *slots = frames;
        self.width = width;
        self.height = height;
        self.depth = depth;
        Ok(())
    }

    pub fn poll(&self, conn: &Connection, serial: u64) -> u32 {
        if self.open {
            conn.wait(self.id, serial, 0)
        } else {
            DONE
        }
    }

    pub fn append(&mut self, index: usize, bytes: &mut u32, nal: &[u8]) -> Result<(), Status> {
        let buffer = &self.streams[index];
        let start = *bytes as usize;
        if buffer.map.is_null() || start > buffer.size || nal.len() > buffer.size - start {
            return Err(Status::Damaged);
        }
        // SAFETY: A busy bit reserves the mapping for the sole feeder. Previous
        // DMA reads have ended. The NAL lives outside the checked destination.
        unsafe {
            buffer
                .map
                .add(start)
                .copy_from_nonoverlapping(nal.as_ptr(), nal.len())
        };
        *bytes += nal.len() as u32;
        Ok(())
    }

    pub fn sync(&self, conn: &Connection, stream: usize) {
        // SAFETY: The feeder has finished writing this reserved bitstream.
        unsafe { api::mhk_sync(&conn.client, &self.streams[stream]) };
    }

    pub fn frame(&mut self, slot: usize) -> Frame {
        Frame {
            buffer: core::mem::take(&mut self.frame[slot]),
            pitch: self.sizes.luma_pitch,
            chroma: self.sizes.chroma_offset,
        }
    }

    pub fn put_frame(&mut self, slot: usize, frame: Frame) {
        self.frame[slot] = frame.buffer;
    }
}

// Only the worker can borrow the completed frame, before releasing its use count.
pub(super) struct Frame {
    buffer: Buffer,
    pub pitch: u32,
    pub chroma: u32,
}

impl Frame {
    pub fn synced(&self, conn: &Connection) -> Option<(*const u8, usize)> {
        // SAFETY: The worker has observed MH_DONE. It holds the frame through
        // the client's synchronous copy, before reuse or session replacement.
        unsafe { api::mhk_sync(&conn.client, &self.buffer) }
            .then_some((self.buffer.map, self.buffer.size))
    }
}
