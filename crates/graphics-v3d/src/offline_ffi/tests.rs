// Port of tests/graphics/offline_parity.c at 8b9bac3b.
use super::{
    Buffer, MAX_SUBMITS, Offline, SubmitCl, SubmitCsd, SubmitTfu, initialize, mf_offline_ops,
};
use core::mem::{offset_of, size_of_val};
use core::{ptr, slice};
use std::{boxed::Box, vec, vec::Vec};

const MAX_BOS: usize = 1024;

/// # Safety
/// Every byte, including structure padding, must have been initialized.
unsafe fn bytes<T: ?Sized>(value: &T) -> &[u8] {
    // SAFETY: The caller initialized the full object representation. The
    // returned slice shares its lifetime and does not permit mutation.
    unsafe { slice::from_raw_parts(ptr::from_ref(value).cast(), size_of_val(value)) }
}

fn parameters(state: &mut Offline, hub_ident3: u64) {
    // native/mfv3d_device_abi.c checks these IDs against drm_v3d_param.
    let mut values = [0; 18]; // through CONTEXT_RESET_COUNTER + 1
    values[3] = hub_ident3;
    values[4] = 0x0744_3356;
    values[5] = 0x2000_0441;
    values[7..=9].fill(1);
    for (id, expected) in values.into_iter().enumerate() {
        let mut value = u64::MAX;
        // SAFETY: The identity fields are initialized and the output is separate.
        let supported =
            unsafe { super::read_parameter(ptr::from_mut(state).cast(), id as u32, &mut value) };
        assert_eq!(supported, expected != 0);
        assert_eq!(value, if supported { expected } else { u64::MAX });
    }
}

struct Buffers<'a> {
    state: &'a mut Offline,
    slots: Box<[Buffer]>,
    live: Vec<*mut Buffer>,
}

impl Buffers<'_> {
    fn allocate(&mut self, index: usize, size: u32, mapped: bool, handle: u32, offset: u32) {
        let mut name = [0; 32];
        name[..9].copy_from_slice(b"untouched");
        let bo = &mut self.slots[index];
        *bo = Buffer {
            no_post_sync: true,
            upload_bytes: 123,
            name,
            ..Buffer::default()
        };
        let before = (self.state.buffers.last_handle, self.state.buffers.next_va);
        let ctx = ptr::from_mut(&mut *self.state).cast();
        // SAFETY: The backend is exclusive and the separate boxed slots
        // remain at fixed addresses through the matching bo_free calls.
        let accepted = unsafe {
            if index == 0 {
                super::allocate_request(ctx, size, ptr::null(), None, bo)
            } else {
                super::allocate_request(ctx, size, c"buffer".as_ptr(), Some(mapped), bo)
            }
        };
        assert_eq!(accepted, index != MAX_BOS);
        let counters = if accepted {
            self.live.push(ptr::from_mut(bo));
            (handle, offset.wrapping_add(size).wrapping_add(4096))
        } else {
            before
        };
        let table = &self.state.buffers;
        assert_eq!(table.bo_count as usize, self.live.len());
        assert_eq!((table.last_handle, table.next_va), counters);
        assert_eq!((bo.handle, bo.offset), (handle, offset));
        assert_eq!(bo.size, if accepted { size } else { 0 });
        assert_eq!(bo.no_sync, accepted && !mapped);
        assert!(bo.no_post_sync);
        assert_eq!(bo.upload_bytes, 123);
        assert_eq!(bo.name, name);
        if accepted && mapped {
            assert!(!bo.map.is_null());
            assert_eq!(bo.map.addr() % 4096, 0);
            assert!(size <= 8192);
            // SAFETY: A successful mapped allocation returns this many
            // initialized bytes. This fixture owns the only active view.
            let map = unsafe { slice::from_raw_parts_mut(bo.map.cast::<u8>(), size as usize) };
            assert!(map.iter().all(|&byte| byte == 0));
            map.fill(0x8c);
        } else {
            assert!(bo.map.is_null());
        }
    }

    fn release(&mut self, index: usize) {
        let bo = &mut self.slots[index];
        let slot = self.live.iter().position(|&p| ptr::eq(p, bo)).unwrap();
        // SAFETY: This live slot belongs to the backend. Its mapping has
        // no outstanding borrows and is released exactly once.
        unsafe { super::release(ptr::from_mut(&mut *self.state).cast(), bo) };
        assert!(bo.map.is_null());
        self.live.swap_remove(slot);
        let table = &self.state.buffers;
        assert_eq!(table.bo_count as usize, self.live.len());
        assert_eq!(&table.bos[..self.live.len()], self.live);
    }
}

fn buffers(state: &mut Offline) {
    let mut pool = Buffers {
        state,
        slots: (0..=MAX_BOS).map(|_| Buffer::default()).collect(),
        live: Vec::new(),
    };
    pool.allocate(0, 8192, true, 1, 0x0010_0000);
    pool.allocate(1, 4096, false, 2, 0x0010_3000);
    pool.allocate(2, 4096, true, 3, 0x0010_5000);
    pool.release(1);
    pool.release(0);
    pool.release(2);

    // Both the virtual address and the handle wrap at 32 bits.
    pool.state.buffers.next_va = 0xffff_e000;
    pool.state.buffers.last_handle = u32::MAX - 1;
    let address = |i: usize| 0xffff_e000u32.wrapping_add(i as u32 * 8192);
    for i in 0..MAX_BOS {
        pool.allocate(i, 4096, i == 0, (i as u32).wrapping_sub(1), address(i));
    }
    assert_eq!(pool.state.buffers.bo_count as usize, MAX_BOS);
    pool.allocate(MAX_BOS, 4096, true, 0, 0);
    pool.release(4);
    pool.allocate(4, 4096, true, MAX_BOS as u32 - 1, address(MAX_BOS));
    for i in 0..MAX_BOS {
        pool.release(i);
    }
    assert_eq!(pool.state.buffers.bo_count, 0);
}

fn submissions(state: &mut Offline) {
    // SAFETY: All fields are integers or bool. Zero is valid for each.
    // Keep the records in their original allocations to preserve zero padding.
    let (mut cl, mut tfu, mut csd) = unsafe {
        (
            Box::<[SubmitCl]>::new_zeroed_slice(MAX_SUBMITS + 1).assume_init(),
            Box::<[SubmitTfu]>::new_zeroed_slice(MAX_SUBMITS + 1).assume_init(),
            Box::<[SubmitCsd]>::new_zeroed_slice(MAX_SUBMITS + 1).assume_init(),
        )
    };
    let ctx = ptr::from_mut(&mut *state).cast();
    for i in 0..=MAX_SUBMITS {
        cl[i].bcl_start = i as u32 + 123;
        cl[i].bo_nosync_mask = u64::MAX - i as u64;
        cl[i].bo_upload_bytes[crate::abi::MAX_JOB_BOS - 1] = i as u32;
        cl[i].prefer_userspace_sync = i & 1 != 0;
        tfu[i].icfg = i as u32 + 456;
        tfu[i].bo_post_nosync_mask = i as u32 & 15;
        csd[i].cfg[0] = i as u32 + 789;
        csd[i].bo_post_nosync_mask = u64::MAX - i as u64;
        let accepted = i < MAX_SUBMITS;
        // SAFETY: This thread owns all three queues. Each input is a
        // complete aligned job stored separately from the backend.
        unsafe {
            assert_eq!((super::OFFLINE.submit_cl)(ctx, &cl[i]), accepted);
            assert_eq!((super::OFFLINE.submit_tfu)(ctx, &tfu[i]), accepted);
            assert_eq!((super::OFFLINE.submit_csd)(ctx, &csd[i]), accepted);
        }
    }
    assert_eq!(state.cl_count as usize, MAX_SUBMITS);
    assert_eq!(state.tfu_count as usize, MAX_SUBMITS);
    assert_eq!(state.csd_count as usize, MAX_SUBMITS);
    // SAFETY: The boxed inputs were zeroed in place, including padding.
    // The logs contain byte-for-byte copies of the accepted records.
    unsafe {
        assert!(bytes(&state.cl) == bytes(&cl[..MAX_SUBMITS]));
        assert!(bytes(&state.tfu) == bytes(&tfu[..MAX_SUBMITS]));
        assert!(bytes(&state.csd) == bytes(&csd[..MAX_SUBMITS]));
    }
}

pub(super) fn run() {
    // Keep the two-megabyte object off the test thread's stack.
    let mut storage = Box::<Offline>::new_uninit();
    let state = storage.as_mut_ptr();
    // SAFETY: The allocation is exclusive and uninitialized. initialize
    // overwrites the entire object and leaves every field valid.
    let mut state = unsafe {
        state.cast::<u8>().write_bytes(0x5a, size_of::<Offline>());
        initialize(state);
        storage.assume_init()
    };
    let mut expected = vec![0; size_of::<Offline>()];
    for (offset, value) in [
        (offset_of!(Offline, buffers.next_va), 0x0010_0000u32),
        (offset_of!(Offline, identity.core_ident0), 0x0744_3356),
        (offset_of!(Offline, identity.core_ident1), 0x2000_0441),
        (offset_of!(Offline, identity.hub_ident3), 0x0000_0700),
    ] {
        expected[offset..offset + 4].copy_from_slice(&value.to_ne_bytes());
    }
    // SAFETY: Initialization zeroes the object in place, including padding.
    assert!(unsafe { bytes(&*state) } == expected);
    // Check registration independently of the Rust operation under test.
    macro_rules! callback {
        ($field:ident) => {
            assert_eq!(
                mf_offline_ops.$field.unwrap() as *const (),
                super::$field as *const ()
            );
        };
    }
    callback!(bo_alloc);
    callback!(bo_alloc_ex);
    callback!(bo_free);
    assert!(mf_offline_ops.bo_sync.is_none());
    callback!(submit_cl);
    callback!(submit_tfu);
    callback!(submit_csd);
    callback!(wait_idle);
    callback!(get_param);
    assert!(super::idle());
    parameters(&mut state, 7 << 8);
    state.identity.hub_ident3 = 10 << 8;
    parameters(&mut state, 10 << 8);
    buffers(&mut state);
    submissions(&mut state);
}
