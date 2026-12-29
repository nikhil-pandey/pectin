//! kern.h's output slots are observed on failed calls as well as successful ones.

use super::*;
use core::mem::{MaybeUninit, take};

// SAFETY: The C client lends an exclusive output, including on failure.
#[unsafe(no_mangle)]
extern "C" fn mhk_connect(slot: &mut MaybeUninit<Client>) -> bool {
    let client = Client::connect();
    let connected = client.is_some();
    slot.write(client.unwrap_or_default());
    connected
}

// SAFETY: The caller hands back the idle port after releasing its sessions and mappings.
#[unsafe(no_mangle)]
extern "C" fn mhk_disconnect(client: &mut Client) {
    drop(take(client));
}

// SAFETY: kern.h returns the initialized header even for a rejected reply.
#[unsafe(no_mangle)]
extern "C" fn mhk_query(client: &Client, slot: &mut MaybeUninit<Caps>) -> bool {
    client.query(slot.write(Caps::default()))
}

// SAFETY: The caller owns any mapping until mhk_destroy and receives zeros on failure.
#[unsafe(no_mangle)]
extern "C" fn mhk_create(client: &Client, bytes: usize, slot: &mut MaybeUninit<Buffer>) -> bool {
    let buffer = client.create(bytes);
    let mapped = buffer.is_some();
    slot.write(buffer.unwrap_or_default());
    mapped
}

// SAFETY: kern.h returns an empty descriptor or the client's unused mapping.
#[unsafe(no_mangle)]
unsafe extern "C" fn mhk_destroy(client: &Client, buffer: &mut Buffer) {
    // SAFETY: All readers and writers have released this mapping.
    unsafe { client.destroy(buffer) }
}

// SAFETY: kern.h requires the caller to serialize DMA and CPU access.
#[unsafe(no_mangle)]
unsafe extern "C" fn mhk_sync(client: &Client, buffer: &Buffer) -> bool {
    // SAFETY: The caller keeps this buffer on the client across the handoff.
    unsafe { client.sync(buffer) }
}

// SAFETY: The descriptor names live buffers and the caller lends an exclusive output.
#[unsafe(no_mangle)]
unsafe extern "C" fn mhk_open(
    client: &Client,
    open: &Open,
    session: &mut MaybeUninit<u32>,
) -> bool {
    // SAFETY: The caller keeps the buffers through the last associated job.
    let Some(id) = (unsafe { client.open(open) }) else {
        return false;
    };
    session.write(id);
    true
}

// SAFETY: kern.h transfers the idle session back to its owner.
#[unsafe(no_mangle)]
unsafe extern "C" fn mhk_close(client: &Client, session: u32) {
    // SAFETY: No further submissions use the transferred session.
    unsafe { client.close(session) }
}

// SAFETY: kern.h lends the entire variable-sized message and a disjoint output slot.
#[unsafe(no_mangle)]
unsafe extern "C" fn mhk_submit(client: &Client, job: *const Job, serial: *mut u64) -> Submission {
    // SAFETY: The input includes all declared FIFO words and the caller retains
    // every submitted buffer through hardware completion.
    unsafe { client.submit(job, serial) }
}

// SAFETY: The native waiter lends a live client and an optional exclusive output.
#[unsafe(no_mangle)]
extern "C" fn mhk_wait(
    client: &Client,
    session: u32,
    serial: u64,
    timeout_us: u32,
    took_us: Option<&mut MaybeUninit<u32>>,
) -> u32 {
    let (state, duration) = client.wait(session, serial, timeout_us);
    if let (Some(slot), Some(micros)) = (took_us, duration) {
        slot.write(micros);
    }
    state
}
