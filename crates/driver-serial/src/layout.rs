//! Invariants from native/line.hpp at f5c9d2c5, including the queue
//! storage in each boot-lifetime IORS232SerialStreamSync extension.
use crate::line::Line;
use crate::port::{Event, Observation, Port, Status, Transfer};
use crate::queue::{CAPACITY, Cursor, Flow, Queue};
use core::mem::{align_of, offset_of, size_of};
use pectin_driver_serial_stream::{event, state};

const _: () = {
    assert!(size_of::<Line>() == 20 && align_of::<Line>() == 4);
    assert!(offset_of!(Line, rate) == 0 && offset_of!(Line, bits) == 4);
    assert!(offset_of!(Line, parity) == 8 && offset_of!(Line, stops) == 12);
    assert!(offset_of!(Line, send_break) == 16);
    assert!(size_of::<Cursor>() == 8 && align_of::<Cursor>() == 4);
    assert!(offset_of!(Cursor, first) == 0 && offset_of!(Cursor, count) == 4);
    assert!(size_of::<Queue>() == 8200 && align_of::<Queue>() == 4);
    assert!(offset_of!(Queue, cursor) == 0 && offset_of!(Queue, bytes) == 8);
    assert!(size_of::<Flow>() == 12 && align_of::<Flow>() == 4);
    assert!(offset_of!(Flow, flags) == 0 && offset_of!(Flow, wired) == 4);
    assert!(offset_of!(Flow, paused) == 5 && offset_of!(Flow, throttled) == 6);
    assert!(offset_of!(Flow, xon) == 7 && offset_of!(Flow, xoff) == 8);
    assert!(offset_of!(Flow, urgent) == 9 && offset_of!(Flow, control_pending) == 10);
    assert!(offset_of!(Flow, awaiting_tx) == 11);
    assert!(size_of::<Port>() == 40 && align_of::<Port>() == 8);
    assert!(offset_of!(Port, line) == 0 && offset_of!(Port, tx) == 8 && offset_of!(Port, rx) == 16);
    assert!(offset_of!(Port, flags) == 24 && offset_of!(Port, flow) == 32);
    assert!(size_of::<Status>() == 1 && align_of::<Status>() == 1);
    assert!(
        Status::Success as u8 == 0 && Status::NotOpen as u8 == 1 && Status::Unsupported as u8 == 2
    );
    assert!(Status::BadArgument as u8 == 3 && Status::Busy as u8 == 4 && Status::Wait as u8 == 5);
    assert!(size_of::<Observation>() == 16 && align_of::<Observation>() == 8);
    assert!(
        offset_of!(Observation, drain_ns) == 0
            && offset_of!(Observation, flags) == 8
            && offset_of!(Observation, status) == 12
    );
    assert!(size_of::<Transfer>() == 8 && align_of::<Transfer>() == 4);
    assert!(offset_of!(Transfer, count) == 0 && offset_of!(Transfer, status) == 4);
    assert!(size_of::<Event>() == 12 && align_of::<Event>() == 4);
    assert!(
        offset_of!(Event, code) == 0
            && offset_of!(Event, value) == 4
            && offset_of!(Event, status) == 8
    );
    assert!(CAPACITY == 4096);
    assert!(event::VALID_DATA_BYTE == 85 && event::LINE_BREAK == 249);
    assert!(
        event::HARDWARE_OVERRUN == 104
            && event::INTEGRITY_ERROR == 96
            && event::FRAMING_ERROR == 92
    );
    assert!(state::TX_EMPTY == 0x0400_0000 && state::TX_LOW == 0x0200_0000);
    assert!(state::TX_HIGH == 0x0100_0000 && state::TX_FULL == 0x0080_0000);
    assert!(state::TX_ENABLE == 0x2000_0000 && state::RX_ENABLE == 0x0040_0000);
    assert!(
        state::ACQUIRED == 0x8000_0000
            && state::ACTIVE == 0x4000_0000
            && state::TX_BUSY == 0x1000_0000
    );
    assert!(
        state::TX_EVENT == 0x0800_0000
            && state::RX_EVENT == 0x0010_0000
            && state::RTS == 4
            && state::CTS == 32
    );
    assert!(
        event::END_OF_QUEUE == 0
            && event::ACTIVE == 5
            && event::TX_SIZE == 11
            && event::RX_SIZE == 15
    );
    assert!(
        event::TX_AVAILABLE == 35
            && event::RX_AVAILABLE == 39
            && event::TX_FLUSH == 40
            && event::RX_FLUSH == 47
    );
    assert!(
        event::DATA_RATE == 51
            && event::RX_DATA_RATE == 55
            && event::DATA_SIZE == 59
            && event::RX_DATA_SIZE == 63
    );
    assert!(
        event::DATA_INTEGRITY == 67
            && event::RX_DATA_INTEGRITY == 71
            && event::DELAY == 75
            && event::FLOW_CONTROL == 83
    );
    assert!(event::XOFF == 233 && event::XON == 237);
    assert!(event::STOP_BITS == 243 && event::RX_STOP_BITS == 247);
};
