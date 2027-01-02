//! Each child uses a private mapping. All unaligned word accesses are ARM64
//! instructions, so the compiler cannot split or realign them.
use crate::process;
pub(super) use native::Page;

const TIMES: u32 = 200_000;
const THREADS: usize = 4;

pub(super) fn each() -> i32 {
    let Some(mut page) = Page::new() else {
        return 1;
    };
    for offset in 1..8 {
        let at = 16 + offset;
        let word = page.word(at);
        let value = 0x1122_3344_5566_7788;
        word.store(5);
        if word.load() != 5 || word.add(3) != 5 || word.swap(value) != 8 {
            return 1;
        }
        if word.compare_swap(value, 9) != value || word.load_rcpc() != 9 {
            return 1;
        }
        word.store_unscaled(value);
        if word.load_unscaled() != value {
            return 1;
        }
        let bytes = page.prefix();
        if bytes[..at].iter().chain(&bytes[at + 8..]).any(|&b| b != 0) {
            return 1;
        }
        bytes.fill(0);
    }
    0
}

pub(super) fn threads() -> i32 {
    let Some(mut page) = Page::new() else {
        return 1;
    };
    let word = page.word(5);
    i32::from(!word.concurrent_adds() || word.load() != THREADS as u64 * u64::from(TIMES))
}

impl Page {
    pub(super) fn prepare_shared(&mut self) {
        self.prefix()[1..9].copy_from_slice(&41u64.to_ne_bytes());
    }

    pub(super) fn copy_on_write(&mut self) -> i32 {
        let word = self.word(1);
        i32::from(word.add(1) != 41 || word.load() != 42)
    }

    pub(super) fn parent_unchanged(&mut self) -> bool {
        self.prefix()[1] == 41
    }
}

pub(super) fn across_16_bytes() -> i32 {
    let Some(mut page) = Page::new() else {
        return 1;
    };
    page.word(9).add(1) as i32
}

pub(super) fn read_only() -> i32 {
    let Some(page) = Page::new() else {
        return 1;
    };
    page.read_only_add()
}

pub(super) fn time() -> i32 {
    let Some(mut page) = Page::new() else {
        return 1;
    };
    for offset in [0, 5] {
        let word = page.word(offset);
        let start = process::now();
        for _ in 0..TIMES {
            word.add(1);
        }
        process::atomic_time((process::now() - start) / f64::from(TIMES), offset as u32);
    }
    process::flush();
    0
}

#[path = "memory.rs"]
mod native;
