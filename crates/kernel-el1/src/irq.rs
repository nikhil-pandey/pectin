//! GIC-400 interrupt ownership from kernel/translation/gic.h at a97cc21.
//! A higher-priority IRQ can arrive between the initial peek and acknowledgment.

pub const ID_MASK: u32 = 1023;
pub const VIRTUAL_TIMER: u32 = 27;
const LAST_NORMAL: u32 = 1019;

// The host workload compares these discriminants with enum irq_owner in gic.h.
#[derive(PartialEq, Eq)]
#[repr(u32)]
pub enum Owner {
    Spurious,
    Clock,
    Early,
    Redeliver,
}

pub fn claim_locally(attached: bool, hint: u32) -> bool {
    !attached || (hint & ID_MASK) == VIRTUAL_TIMER
}

pub fn owner_of(attached: bool, token: u32) -> Owner {
    match token & ID_MASK {
        id if id > LAST_NORMAL => Owner::Spurious,
        VIRTUAL_TIMER => Owner::Clock,
        _ if attached => Owner::Redeliver,
        _ => Owner::Early,
    }
}
