//! Join dispatch, failure reporting and wakeups from drivers/wifi/wifi_native_boot.cpp.
#![forbid(unsafe_code)]

#[repr(u8)]
pub enum JoinSource {
    None,
    New,
    Replace,
    Retry,
}

pub fn join_source(
    requested: bool,
    associated: bool,
    connected: bool,
    pending_retry: bool,
    saved: bool,
    radio_up: bool,
) -> JoinSource {
    // Only retries depend on radio power. A new request takes precedence
    // and reports the old link down before submitting its replacement.
    if requested {
        if associated || connected {
            JoinSource::Replace
        } else {
            JoinSource::New
        }
    } else if pending_retry && saved && radio_up {
        JoinSource::Retry
    } else {
        JoinSource::None
    }
}

#[repr(C)]
pub struct FailedJoin {
    pub connect_complete: bool,
    pub associated: bool,
    pub saved: bool,
    pub retries: u8,
    pub radio_up: bool,
    pub leave: bool,
    pub abort: bool,
    pub requested: bool,
}

#[repr(u8)]
pub enum Failure {
    Retry,
    Association,
    Handshake,
    LinkLost,
}

impl FailedJoin {
    pub fn action(self) -> Failure {
        if self.connect_complete {
            Failure::LinkLost
        } else if self.associated {
            // A wrong password can look like an ordinary disconnect after
            // association. Report that failure immediately to macOS.
            Failure::Handshake
        } else if self.saved
            && self.retries < 2
            && self.radio_up
            && !self.leave
            && !self.abort
            && !self.requested
        {
            Failure::Retry
        } else {
            Failure::Association
        }
    }
}

#[cfg(all(target_os = "none", not(feature = "debug-station")))]
pub(crate) mod timing {
    // ControlLink::Station and TxRing in cyw43455_link.hpp.
    const JOINING: u8 = 1;
    const ASSOCIATED: u8 = 2;
    pub(crate) const CONNECTED: u8 = 3;
    const TX_IDLE: u8 = 0;
    const TX_MORE: u8 = 1;
    const TX_RETRY: u8 = 2;

    pub struct WorkerSchedule {
        pub interrupt_ms: u16,
        pub poll_up_ms: u8,
        pub poll_down_ms: u8,
        pub telemetry_us: u32,
    }

    pub fn schedule(station: u8, tx: u8, rx_more: bool, retry_pending: bool) -> WorkerSchedule {
        let active = tx != TX_IDLE || matches!(station, JOINING | ASSOCIATED | CONNECTED);
        let interrupt_ms = if tx == TX_MORE || rx_more || retry_pending {
            0 // Drain again before rearming DAT1.
        } else if tx == TX_RETRY {
            1
        } else {
            match station {
                JOINING | ASSOCIATED => 50,
                CONNECTED => 1_000,
                _ => 60_000,
            }
        };
        WorkerSchedule {
            interrupt_ms,
            poll_up_ms: if active { 1 } else { 10 },
            poll_down_ms: if active { 1 } else { 20 },
            telemetry_us: if tx != TX_IDLE || rx_more {
                15_000_000
            } else {
                5_000_000
            },
        }
    }
}
