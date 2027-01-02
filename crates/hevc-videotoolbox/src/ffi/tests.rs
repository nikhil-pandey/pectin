//! Compressed samples, immutable parameter snapshots and replay ownership.
use super::*;
use std::collections::BTreeMap;
use std::vec;
use std::vec::Vec;

const _: () = {
    assert!(MAX_SETS == 48 && kept::LIMIT == 48 << 20);
    assert!(kept::NONE == 0 && kept::TRAIL == 1 && kept::RADL == 2);
    assert!(kept::RASL == 3 && kept::CRA == 4 && kept::START == 5);
};

fn check_sample(data: &[u8], length: usize) {
    let sample = Sample::new(data, length as u32).unwrap();
    // SAFETY: This test has sole ownership through the last payload access.
    let (k, stored) = unsafe {
        (
            &*sample.0,
            slice::from_raw_parts(sample.0.add(1).cast::<u8>(), data.len()),
        )
    };
    assert_eq!(k.refs.load(SeqCst), 1);
    assert_eq!((k.length as usize, k.size), (length, data.len()));
    assert_eq!(stored, data);
    assert!(k.next.is_null() && k.sets.is_null() && !k.reset && k.number == 0 && k.given == 0);
    assert_eq!(
        [k.width, k.height, k.depth, k.full_range, k.left, k.top],
        [0; 6]
    );
    assert!(!k.done && k.status == 0 && k.image.is_null() && k.later.is_null());

    // Every complete payload in this workload is exactly two bytes.
    let mut at = 0;
    let mut first = None;
    let mut strange = false;
    let broken = loop {
        let start = at;
        let next = kept::next(stored, length as u32, &mut at);
        let rest = &data[start..];
        if rest.is_empty() {
            assert_eq!(next, Ok(None));
            assert_eq!(at, start);
            break false;
        }
        if rest.len() < length + 2 {
            assert_eq!(next, Err(()));
            assert_eq!(
                at,
                if rest.len() < length {
                    start
                } else {
                    start + length
                }
            );
            break true;
        }
        let nal = next.unwrap().unwrap();
        assert_eq!(at, start + length + 2);
        assert_eq!(nal.as_ptr(), stored[start + length..].as_ptr());
        assert_eq!(nal, &rest[length..length + 2]);
        let kind = nal[0] >> 1;
        strange |= !(32..=40).contains(&kind);
        if first.is_none() && kind < 32 && nal[0] & 1 == 0 && nal[1] < 8 {
            first = Some((kind, nal[1]));
        }
    };
    assert_eq!(k.broken, broken || (strange && first.is_none()));
    let flags = match first {
        None => (0, false, 0, false),
        Some((kind, temporal)) => {
            let class = match kind {
                6 | 7 => 2,
                8 | 9 => 3,
                21 => 4,
                16..=23 => 5,
                _ => 1,
            };
            (
                class,
                kind <= 14 && kind % 2 == 0,
                u32::from(temporal).wrapping_sub(1),
                (2..=5).contains(&kind),
            )
        }
    };
    assert_eq!((k.kind, k.disposable, k.temporal, k.joins), flags);
}

#[test]
fn picture_classification_and_truncated_prefixes() {
    let mut samples = 0;
    for length in [1, 2, 4] {
        for kind in 0..64 {
            for layer in 0..16 {
                let mut data = [0; 12];
                data[length - 1] = 2;
                data[length] = (kind << 1) | (layer >> 3);
                data[length + 1] = layer;
                // The second VCL cannot supersede an earlier base-layer slice.
                data[2 * length + 1..2 * length + 4].copy_from_slice(&[2, 38, 1]);
                for size in 0..=2 * length + 4 {
                    check_sample(&data[..size], length);
                    samples += 1;
                }
            }
        }
    }
    for data in [&[0][..], &[1, 7], &[2, 38, 9]] {
        check_sample(data, 1);
        samples += 1;
    }
    assert_eq!(samples, 29_699);
}

#[derive(Default)]
struct Snapshots {
    actual: *mut Sets,
    expected: BTreeMap<u16, Vec<u8>>,
    layers: u32,
}

impl Snapshots {
    /// # Safety
    /// Hold a reference to this snapshot throughout the check, or supply null.
    unsafe fn check(&self, raw: *mut Sets, refs: u32) {
        assert_eq!(raw.is_null(), self.expected.is_empty());
        // SAFETY: The caller owns a reference. Snapshot contents are immutable.
        let Some(sets) = (unsafe { raw.as_ref() }) else {
            return;
        };
        assert_eq!(sets.refs.load(SeqCst), refs);
        assert_eq!(sets.count as usize, self.expected.len());
        assert_eq!(sets.layers, self.layers);
        let mut offset = size_of::<Sets>();
        for (index, (&key, nal)) in self.expected.iter().enumerate() {
            assert_eq!(sets.key[index], key);
            assert_eq!(sets.size[index], nal.len());
            assert_eq!(sets.nal[index].addr(), raw.addr() + offset);
            // SAFETY: The live snapshot owns this contiguous payload.
            let payload = unsafe { slice::from_raw_parts(sets.nal[index], nal.len()) };
            assert_eq!(payload, nal);
            offset += nal.len();
        }
    }

    fn update(&mut self, nal: &[u8], key: Option<(u16, u32)>) {
        assert_eq!(kept::identify(nal), key);
        let old = self.actual;
        // SAFETY: The slot keeps the old snapshot live until this extra retain.
        if let Some(sets) = unsafe { old.as_ref() } {
            retain_reference(&sets.refs);
        }
        let accepted =
            key.is_none_or(|(id, _)| self.expected.len() < 48 || self.expected.contains_key(&id));
        let changed = accepted
            && key.is_some_and(|(id, _)| self.expected.get(&id).map(Vec::as_slice) != Some(nal));
        // SAFETY: The slot is exclusive and owns its reference. The input outlives the copy.
        assert_eq!(unsafe { add_set(&mut self.actual, nal) }, accepted);
        assert_eq!(old != self.actual, changed);
        let refs = if changed { 1 } else { 2 };
        // SAFETY: Our extra reference pins even a replaced snapshot.
        unsafe { self.check(old, refs) };
        if changed {
            let (id, layers) = key.unwrap();
            self.expected.insert(id, nal.to_vec());
            self.layers = self.layers.max(layers);
        }
        // SAFETY: The current slot owns its reference. Return the extra one on old.
        unsafe {
            self.check(self.actual, refs);
            release_sets(old);
        }
    }
}

impl Drop for Snapshots {
    fn drop(&mut self) {
        // SAFETY: Return the slot's owned reference, including a null slot.
        unsafe { release_sets(self.actual) };
    }
}

#[test]
fn snapshot_replacement_sorting_and_capacity() {
    let mut sets = Snapshots::default();
    let mut sps = [0; 112];
    sps[..7].copy_from_slice(&[66, 1, 0, 0, 0, 3, 1]);
    for (i, byte) in sps.iter_mut().enumerate().skip(7) {
        *byte = (i * 37) as u8;
    }
    // The escape at byte 5 and profile flags 0x5075 put the first Golomb
    // code at these byte offsets. The missing suffix is read as zero bits.
    let identifiers = [
        (16, 1),
        (19, 0),
        (20, 0),
        (20, 0),
        (20, 0),
        (21, 17),
        (33, 0),
        (34, 0),
    ];
    for (more, (offset, id)) in identifiers.into_iter().enumerate() {
        sps[2] = (more << 1) as u8;
        for size in 0..=sps.len() {
            let id = if size <= offset { 255 } else { id };
            sets.update(
                &sps[..size],
                (size >= 3).then_some((0x2100 | id, more as u32 + 1)),
            );
        }
    }
    assert_eq!(sets.layers, 8);
    sets.update(&[64, 1, 0x80], Some((0x2008, 1)));
    sets.update(&[78, 1, 0x80], None);
    drop(sets);

    let mut sets = Snapshots::default();
    for id in (0..48_u16).rev().chain([48]) {
        let zeros = (id + 1).ilog2();
        let [hi, lo] = ((id + 1) << (15 - 2 * zeros)).to_be_bytes();
        sets.update(&[68, 1, hi, lo, 0], Some((0x2200 | id, 1)));
    }
    for _ in 0..2 {
        sets.update(&[68, 1, 0x80, 0, 1], Some((0x2200, 1)));
    }
}

static RELEASES: AtomicU32 = AtomicU32::new(0);

pub(crate) fn release(image: *const c_void) {
    assert_eq!(image, (&raw const RELEASES).cast());
    RELEASES.fetch_add(1, SeqCst);
}

#[derive(Default)]
struct Replay {
    list: List,
    sets: Snapshots,
    added: u32,
}

impl Replay {
    fn check(&self, first: u32, cra: u32, lost: bool) {
        let count = if first == 0 {
            0
        } else {
            self.added - first + 1
        };
        assert_eq!(self.list.lost, lost);
        assert_eq!(self.list.cra.is_null(), cra == 0);
        assert_eq!(self.list.last.is_null(), first == 0);
        let bytes = if self.added == 19 {
            48 << 20
        } else {
            count as usize * 126
        };
        assert_eq!(self.list.bytes, bytes);
        assert_eq!(RELEASES.load(SeqCst), self.added - count);
        // SAFETY: The slot and every linked sample own references to the snapshot.
        unsafe { self.sets.check(self.sets.actual, 1 + count) };
        let mut next = self.list.first;
        for number in first..first + count {
            // SAFETY: Each link owns a live reference and the list is idle.
            let k = unsafe { next.as_ref() }.unwrap();
            assert_eq!(k.number, u64::from(number));
            assert_eq!(k.refs.load(SeqCst), 1);
            assert_eq!(k.sets, self.sets.actual);
            assert_eq!(self.list.cra == next, number == cra);
            assert_eq!(self.list.last == next, number == self.added);
            next = k.next;
        }
        assert!(next.is_null());
    }

    fn add(&mut self, kind: u8, reset: bool, first: u32, cra: u32, lost: bool) {
        self.added += 1;
        let size = if self.added == 19 {
            (48 << 20) - 2 * size_of::<Kept>() - 6
        } else {
            6
        };
        let mut data = vec![0; size];
        data[..4].copy_from_slice(&((size - 4) as u32).to_be_bytes());
        data[4..6].copy_from_slice(&[kind << 1, 1]);
        let sample = Sample::new(&data, 4).unwrap();
        drop(data);
        // SAFETY: Only the fresh sample is writable. The snapshot owner
        // lends a live reference for the sample's additional retain.
        unsafe {
            let k = &mut *sample.0;
            k.number = u64::from(self.added);
            k.reset = reset;
            k.image = (&raw const RELEASES).cast_mut().cast();
            k.sets = self.sets.actual;
            retain_reference(&(*k.sets).refs);
        }
        // SAFETY: Hold one block reference while transferring another into replay.
        kept::add(&mut self.list, unsafe { Sample::retain(sample.0) });
        // SAFETY: The simulated block still owns its reference.
        let refs = unsafe { (*sample.0).refs.load(SeqCst) };
        assert_eq!(refs, if first == 0 { 1 } else { 2 });
        drop(sample);
        self.check(first, cra, lost);
    }
}

#[test]
fn key_pictures_references_and_history_limit() {
    let mut history = Replay::default();
    history.sets.update(&[64, 1, 0x10], Some((0x2001, 1)));
    // Each row gives the NAL type, first retained picture and pending CRA.
    for (kind, first, cra) in [
        (1, 0, 0),
        (32, 0, 0),
        (19, 3, 0),
        (0, 3, 0),
        (21, 3, 5),
        (6, 3, 5),
        (8, 3, 5),
        (1, 5, 0),
        (21, 5, 9),
        (21, 9, 10),
        (7, 9, 10),
        (19, 12, 0),
        (0, 12, 0),
    ] {
        history.add(kind, false, first, cra, false);
    }
    history.add(0, true, 0, 0, false);
    history.add(21, true, 15, 0, false);
    history.list.clear(true);
    history.check(0, 0, true);
    history.add(1, false, 0, 0, true);
    history.add(19, false, 17, 0, false);
    history.add(21, false, 17, 18, false);
    // Picture 19 leaves exactly 48 MiB after dropping the preceding IDR.
    history.add(8, false, 18, 0, false);
    history.add(0, false, 0, 0, true);
    history.add(21, false, 21, 0, false);
    history.list.clear(false);
    history.check(0, 0, false);
}
