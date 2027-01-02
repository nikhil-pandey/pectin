//! Direct service doubles from the Apple silicon startup workload.
#![forbid(unsafe_code)]

use std::ffi::c_char;

use crate::{MEDIA, native, record};

pub(crate) use native::{allocate, load, log, lookup, parse, publish_sites, resolved};

macro_rules! notification {
    ($name:ident, $event:literal) => {
        pub(crate) fn $name() {
            record($event);
        }
    };
}
macro_rules! registration {
    ($name:ident, $event:literal) => {
        pub(crate) fn $name() -> bool {
            record($event)
        }
    };
}

notification!(boot, "tree");
notification!(prepare, "console");
notification!(pins, "pins");
notification!(mac, "mac");
registration!(sync, "sync");
registration!(aes, "aes");
registration!(mailbox, "mailbox");
notification!(board, "board");
notification!(store, "store");
registration!(sd, "sd");
registration!(nvme, "nvme");
registration!(gpu, "gpu");
registration!(accelerator, "accelerator");
registration!(display, "display");
registration!(ethernet, "ethernet");
notification!(wifi, "wifi");
registration!(button, "button");
registration!(smc, "smc");
notification!(release, "release sd");
notification!(audio, "audio");
registration!(camera, "camera");

notification!(rp1, "rp1");
notification!(keys, "keystore");
registration!(led, "led");
registration!(rtc, "rtc");
registration!(nvram, "nvram");
registration!(fan, "fan");
registration!(bluetooth, "bt");

pub(crate) fn verify(id: u64, path: *const c_char) {
    assert_eq!(id, MEDIA);
    native::check_name(path);
    record("verify");
}

pub(crate) fn uuid(id: u64) {
    assert_eq!(id, MEDIA);
    record("uuid");
}
