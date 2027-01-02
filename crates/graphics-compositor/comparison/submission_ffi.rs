//! The pool fixture advances its scripted queue after a successful submission.
#![allow(
    unsafe_code,
    reason = "Unique submission.h export for the pool comparison"
)]

use crate::submission::Slots;

// SAFETY: Unique submission.h export with checked Slots layout.
#[unsafe(no_mangle)]
extern "C" fn pectin_submitted(slots: Slots) -> Slots {
    slots.submitted()
}
