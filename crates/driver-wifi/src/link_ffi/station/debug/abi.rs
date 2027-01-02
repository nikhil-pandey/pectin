//! BSD KPI records and signatures from kernel/runtime/darwin_abi.hpp, 26B131.
use core::ffi::{c_char, c_void};
use core::mem::offset_of;

pub(super) type Object = *mut c_void;
pub(super) type Output = unsafe extern "C" fn(Object, Object) -> i32;
pub(super) type Ioctl = unsafe extern "C" fn(Object, u64, Object) -> i32;

#[repr(C)]
pub(super) struct Init {
    pub unique: *const c_char,
    pub unique_len: u32,
    pub name: *const c_char,
    pub unit: u32,
    pub family: u32,
    pub kind: u32,
    pub output: Output,
    pub demux: unsafe extern "C" fn(Object, Object, *mut c_char, *mut u32) -> i32,
    pub add: unsafe extern "C" fn(Object, u32, *const c_void, u32) -> i32,
    pub delete: unsafe extern "C" fn(Object, u32) -> i32,
    pub check_multi: unsafe extern "C" fn(Object, *const c_void) -> i32,
    pub framer: unsafe extern "C" fn(
        Object,
        *mut Object,
        *const c_void,
        *const c_char,
        *const c_char,
        *mut u32,
        *mut u32,
    ) -> i32,
    pub softc: Object,
    pub ioctl: Ioctl,
    pub unused: [*const c_void; 3],
    pub broadcast: *const u8,
    pub broadcast_len: u32,
}

#[repr(C)]
pub(super) struct Address {
    pub length: u8,
    pub family: u8,
    pub index: u16,
    pub kind: u8,
    pub name_len: u8,
    pub addr_len: u8,
    pub selector_len: u8,
    pub data: [u8; 12],
}

#[repr(C)]
pub(super) struct Statistics {
    pub packets_in: u32,
    pub bytes_in: u32,
    pub other: [u32; 6],
}

const _: () = {
    assert!(size_of::<Init>() == 144 && align_of::<Init>() == 8);
    assert!(offset_of!(Init, name) == 16 && offset_of!(Init, family) == 28);
    assert!(offset_of!(Init, output) == 40 && offset_of!(Init, framer) == 80);
    assert!(offset_of!(Init, softc) == 88 && offset_of!(Init, ioctl) == 96);
    assert!(offset_of!(Init, broadcast) == 128 && offset_of!(Init, broadcast_len) == 136);
    assert!(size_of::<Address>() == 20 && offset_of!(Address, data) == 8);
    assert!(size_of::<Statistics>() == 32 && offset_of!(Statistics, bytes_in) == 4);
};

// SAFETY: These 26B131 imports use the opaque Darwin kernel objects,
// primitive argument sizes and callback signatures in darwin_abi.hpp.
unsafe extern "C" {
    pub(super) fn kpi_IOCreateThread(
        entry: unsafe extern "C" fn(Object),
        context: Object,
    ) -> Object;
    pub(super) fn kpi_IOExitThread();
    pub(super) fn kpi_IOLockAlloc() -> Object;
    pub(super) fn kpi_IOLockLock(lock: Object);
    pub(super) fn kpi_IOLockUnlock(lock: Object);
    pub(super) fn kpi_IOLockFree(lock: Object);
    pub(super) fn kpi_IOLockSleepDeadline(
        lock: Object,
        event: Object,
        deadline: u64,
        kind: u32,
    ) -> i32;
    pub(super) fn kpi_IOLockWakeup(lock: Object, event: Object, one: bool);
    pub(super) fn kpi_kauth_getuid() -> u32;
    pub(super) fn kpi_ifnet_allocate(init: &Init, interface: *mut Object) -> i32;
    pub(super) fn kpi_ifnet_release(interface: Object) -> i32;
    pub(super) fn kpi_ifnet_attach(interface: Object, address: &Address) -> i32;
    pub(super) fn kpi_ifnet_flags(interface: Object) -> u16;
    pub(super) fn kpi_ifnet_set_flags(interface: Object, flags: u16, mask: u16) -> i32;
    pub(super) fn kpi_ifnet_set_mtu(interface: Object, mtu: u32) -> i32;
    pub(super) fn kpi_ifnet_set_addrlen(interface: Object, length: u8) -> i32;
    pub(super) fn kpi_ifnet_set_hdrlen(interface: Object, length: u8) -> i32;
    pub(super) fn kpi_ifnet_softc(interface: Object) -> Object;
    pub(super) fn kpi_ifnet_event(interface: Object, message: Object) -> i32;
    pub(super) fn kpi_ifnet_input_extended(
        interface: Object,
        first: Object,
        last: Object,
        stats: &Statistics,
    ) -> i32;
    pub(super) fn kpi_ifnet_stat_increment_out(
        interface: Object,
        packets: u64,
        bytes: u64,
        errors: u64,
    ) -> i32;
    pub(super) fn kpi_ether_demux(
        interface: Object,
        packet: Object,
        header: *mut c_char,
        family: *mut u32,
    ) -> i32;
    pub(super) fn kpi_ether_add_proto(
        interface: Object,
        family: u32,
        list: *const c_void,
        count: u32,
    ) -> i32;
    pub(super) fn kpi_ether_del_proto(interface: Object, family: u32) -> i32;
    pub(super) fn kpi_ether_check_multi(interface: Object, address: *const c_void) -> i32;
    pub(super) fn kpi_ether_frameout(
        interface: Object,
        packet: *mut Object,
        dest: *const c_void,
        address: *const c_char,
        kind: *const c_char,
        prepend: *mut u32,
        append: *mut u32,
    ) -> i32;
    pub(super) fn kpi_ether_ioctl(interface: Object, command: u32, data: Object) -> i32;
    pub(super) fn kpi_mbuf_allocpacket(
        how: u32,
        length: usize,
        chunks: &mut u32,
        packet: &mut Object,
    ) -> i32;
    pub(super) fn kpi_mbuf_data(packet: Object) -> Object;
    pub(super) fn kpi_mbuf_freem(packet: Object);
    pub(super) fn kpi_mbuf_setdata(packet: Object, data: Object, length: usize) -> i32;
    pub(super) fn kpi_mbuf_pkthdr_setheader(packet: Object, data: Object);
    pub(super) fn kpi_mbuf_pkthdr_setlen(packet: Object, length: usize);
    pub(super) fn kpi_mbuf_pkthdr_setrcvif(packet: Object, interface: Object) -> i32;
    pub(super) fn kpi_mbuf_pkthdr_len(packet: Object) -> usize;
    pub(super) fn kpi_mbuf_copydata(packet: Object, offset: usize, len: usize, out: Object) -> i32;
    pub(super) fn kpi_bpfattach(interface: Object, dlt: u32, len: u32);
}
