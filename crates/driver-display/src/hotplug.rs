//! DDC presence and framebuffer selection from display_hotplug.hpp.
use crate::modes::Mode;

pub mod watch;

// Firmware display indices are compacted. Only GET_DISPLAY_ID identifies
// which HDMI connector the firmware selected.
pub fn port_for_display_id(id: u32) -> i32 {
    match id {
        2 => 0,
        7 => 1,
        _ => -1,
    }
}

pub fn connected_at_boot(scanout: bool, mode: u32) -> bool {
    scanout || mode == 0 || mode == 2
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Identity {
    pub bytes: [u8; 10],
    pub valid: bool,
    pub port: u8,
}

impl Identity {
    // Keep the individual wire fields separate. A whole-identity copy in
    // probe pulls in the compiler's memcpy, which uses XNU's reserved x18.
    fn update(&mut self, seen: Self) {
        // Manufacturer, product and serial, followed by week and year.
        self.bytes[..8].copy_from_slice(&seen.bytes[..8]);
        self.bytes[8..].copy_from_slice(&seen.bytes[8..]);
        self.valid = seen.valid;
        self.port = seen.port;
    }

    // Keep the 10-byte extraction in the ABI caller as well. The out-of-line
    // return buffer pulls in the same freestanding memcpy as a whole update.
    #[inline(always)]
    pub fn read(head: Option<&[u8; 18]>, port: u32) -> Self {
        match head {
            Some([0, 255, 255, 255, 255, 255, 255, 0, bytes @ ..]) => Self {
                bytes: *bytes,
                valid: true,
                port: port as u8,
            },
            _ => Self::default(),
        }
    }
}

impl PartialEq for Identity {
    fn eq(&self, other: &Self) -> bool {
        self.valid == other.valid
            && (!self.valid || (self.port == other.port && self.bytes == other.bytes))
    }
}

#[repr(u8)]
#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(test, derive(Debug))]
pub enum State {
    Absent,
    NoScanout,
    Connected,
}

#[repr(u8)]
#[derive(PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub enum Event {
    None,
    Connect,
    Retry,
    Changed,
    Disconnect,
}

#[repr(C)]
pub struct Monitor {
    pub state: State,
    pub ddc_seen: bool,
    pub id: Identity,
    pub pending: Identity,
    pub ok_streak: u32,
    pub fail_streak: u32,
    pub since_retry_ms: u32,
}

// An LT6911UXC can answer once while restarting. Require a second
// matching response and tolerate two missed polls on a connected display.
const CONFIRM: u32 = 2;
const REMOVE: u32 = 3;
const RETRY_MS: u32 = 5000;

impl Monitor {
    pub fn boot(&mut self, scanout: bool, read: bool, id: Identity, require_probe: bool) {
        self.state = if scanout {
            State::Connected
        } else if read {
            State::NoScanout
        } else {
            State::Absent
        };
        self.ddc_seen = read;
        self.id = id;
        self.pending = id;
        // A primary already running from a mailbox EDID needs fresh confirmations.
        self.ok_streak = if read && !(scanout && require_probe) {
            CONFIRM
        } else {
            0
        };
        self.fail_streak = 0;
        self.since_retry_ms = 0;
    }

    fn missed(&mut self) -> Event {
        self.ok_streak = 0;
        self.pending = Identity::default();
        // A firmware display that never answered on DDC cannot be lost on DDC.
        if self.state == State::Absent || (self.state == State::Connected && !self.ddc_seen) {
            return Event::None;
        }
        self.fail_streak = self.fail_streak.wrapping_add(1);
        if self.fail_streak < REMOVE {
            return Event::None;
        }
        let reported = self.state == State::Connected;
        self.state = State::Absent;
        self.fail_streak = 0;
        self.id = Identity::default();
        self.ddc_seen = false;
        if reported {
            Event::Disconnect
        } else {
            Event::None
        }
    }

    pub fn probe(&mut self, answered: bool, seen: Identity, elapsed_ms: u32) -> Event {
        if !answered {
            return self.missed();
        }
        self.fail_streak = 0;
        if self.ok_streak == 0 || self.pending != seen {
            self.pending.update(seen);
            self.ok_streak = 1;
        } else if self.ok_streak < CONFIRM {
            self.ok_streak += 1;
        }
        let confirmed = self.ok_streak >= CONFIRM;
        match self.state {
            State::Absent if confirmed => return Event::Connect,
            State::NoScanout => {
                if confirmed && self.id != seen {
                    self.since_retry_ms = 0;
                    return Event::Connect;
                }
                self.since_retry_ms = self.since_retry_ms.wrapping_add(elapsed_ms);
                if self.since_retry_ms >= RETRY_MS {
                    self.since_retry_ms = 0;
                    return Event::Retry;
                }
            }
            State::Connected if confirmed && (!self.ddc_seen || self.id != seen) => {
                self.ddc_seen = true;
                self.id.update(seen);
                return Event::Changed;
            }
            _ => {}
        }
        Event::None
    }

    pub fn first_edid_failed(&mut self) {
        self.id = Identity::default();
        self.pending = Identity::default();
        self.ok_streak = 0;
    }

    pub fn report(&mut self, state: State, id: Identity) {
        self.state = state;
        self.id = id;
        self.ddc_seen = id.valid;
        self.since_retry_ms = 0;
        if state != State::NoScanout {
            self.fail_streak = 0;
        }
        if state == State::Connected {
            self.pending = id;
        }
    }

    pub fn settled(&self) -> bool {
        self.state != State::NoScanout
            && self.fail_streak == 0
            && (self.state != State::Absent || self.ok_streak == 0)
            && self.ok_streak != 1
    }
}

pub fn candidates(boot: Mode, preferred: Mode, out: &mut [Mode; 4]) -> u32 {
    let mut count = 0;
    for mode in [boot, preferred, Mode::new(1920, 1080), Mode::new(1024, 768)] {
        if !mode.valid() || out.iter().take(count).any(|entry| *entry == mode) {
            continue;
        }
        if let Some(slot) = out.get_mut(count) {
            *slot = mode;
            count += 1;
        }
    }
    count as u32
}

pub fn frame_ticks(hz: u64, running: u32, preferred: u32) -> u64 {
    let rate = if running != 0 {
        running
    } else if preferred != 0 {
        preferred
    } else {
        60000
    };
    hz.wrapping_mul(1000) / u64::from(rate)
}

// Mirror NotifyClient's storage without taking ownership of any of its handles.
// The native caller releases rights in type order and builds the async references.
#[repr(C)]
pub struct NotifyClient<H> {
    pub user: H,
    pub ports: [H; 12],
    pub callback: u64,
    pub refcon: u64,
    pub hotplug_ref: [u64; 8],
    pub vsync_ref: [u64; 8],
    pub hotplug_armed: bool,
    pub vsync_armed: bool,
}

#[repr(u8)]
#[derive(Clone, Copy, PartialEq)]
pub enum ClientRequest {
    Find,
    FindOrAdd,
    Register,
    Remove,
}

#[repr(u8)]
pub enum ClientAction {
    Missing,
    Found,
    Add,
    Reject,
    DisarmHotplug,
    DisarmVsync,
}

#[repr(C)]
pub struct ClientPlan {
    pub slot: u8,
    pub action: ClientAction,
    pub release: u16,
}

pub fn client_plan<H: Copy + Default + Eq>(
    clients: &[NotifyClient<H>; 16],
    user: H,
    request: ClientRequest,
    kind: u32,
    port: H,
) -> ClientPlan {
    use ClientAction::*;
    use ClientRequest::*;
    let empty = H::default();
    let mut plan = ClientPlan {
        slot: 0,
        action: Missing,
        release: 0,
    };
    if request == Register && (kind >= 12 || user == empty) {
        plan.action = Reject;
        return plan;
    }
    // An earlier free slot must never hide a later registration.
    for (i, client) in clients.iter().enumerate() {
        if client.user == empty || client.user != user {
            continue;
        }
        plan.slot = i as u8;
        plan.action = Found;
        if request == Remove {
            for (index, &right) in client.ports.iter().enumerate() {
                if right != empty {
                    plan.release |= 1 << index;
                }
            }
        } else if request == Register {
            let Some(&old) = client.ports.get(kind as usize) else {
                plan.action = Reject;
                return plan;
            };
            if old != port {
                if old != empty {
                    plan.release = 1 << kind;
                }
                // A changed port invalidates the old callout's async reference.
                plan.action = match kind {
                    0 => DisarmHotplug,
                    5 => DisarmVsync,
                    _ => Found,
                };
            }
        }
        return plan;
    }
    if matches!(request, FindOrAdd | Register)
        && let Some(slot) = clients.iter().position(|client| client.user == empty)
    {
        plan.slot = slot as u8;
        plan.action = Add;
    }
    plan
}

// The kernel owns the port rights and builds each async reference for the sending task.
#[repr(u8)]
pub enum Notification {
    Reject,
    Ignore,
    Disarm,
    NotReady,
    Arm,
}

pub fn notification(kind: u32, callback: u64, registered: bool) -> Notification {
    match kind {
        12.. => Notification::Reject,
        0 | 5 if callback == 0 => Notification::Disarm,
        0 | 5 if registered => Notification::Arm,
        0 | 5 => Notification::NotReady,
        _ => Notification::Ignore,
    }
}
