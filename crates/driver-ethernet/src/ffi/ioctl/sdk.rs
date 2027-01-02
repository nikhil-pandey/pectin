//! Independent Darwin expectations shared with the original interface cases.
//! As a Bazel build tool this emits only compiler assertions against the SDK.
#![forbid(unsafe_code)]

macro_rules! sdk_values {
    ($($name:ident: $ty:ty = $value:expr;)+) => {
        $(pub const $name: $ty = $value;)+

        #[cfg(not(test))]
        fn main() {
            for header in ["sys/ioctl.h", "sys/sockio.h", "net/if.h", "net/if_media.h", "errno.h", "stddef.h"] {
                println!("#include <{header}>");
            }
            $(check(stringify!($name), $name as u64);)+
            check("sizeof(struct ifreq)", 32);
            check("sizeof(struct ifmediareq)", 44);
            check("offsetof(struct ifreq, ifr_mtu)", MTU_OFFSET as u64);
            check("offsetof(struct ifreq, ifr_addr.sa_data)", 18);
            for (field, offset) in [
                ("ifm_current", 16), ("ifm_mask", 20), ("ifm_status", 24),
                ("ifm_active", 28), ("ifm_count", 32), ("ifm_ulist", LIST_OFFSET),
            ] {
                check(&format!("offsetof(struct ifmediareq, {field})"), offset as u64);
            }
        }
    };
}

#[cfg(not(test))]
fn check(expression: &str, expected: u64) {
    println!("_Static_assert(({expression}) == {expected}ULL, \"{expression}\");");
}

pub const MTU_OFFSET: usize = 16;
pub const LIST_OFFSET: usize = 36;

sdk_values! {
    SIOCGIFMEDIA: u64 = 0xc02c_6938;
    SIOCGIFXMEDIA: u64 = 0xc02c_6948;
    SIOCSIFLLADDR: u64 = 0x8020_693c;
    SIOCSIFFLAGS: u64 = 0x8020_6910;
    SIOCSIFMTU: u64 = 0x8020_6934;
    SIOCSIFMEDIA: u64 = 0xc020_6937;
    SIOCADDMULTI: u64 = 0x8020_6931;
    SIOCDELMULTI: u64 = 0x8020_6932;
    SIOCGIFMTU: u64 = 0xc020_6933;
    IFM_ETHER: i32 = 0x20;
    IFM_AUTO: i32 = 0;
    IFM_NONE: i32 = 2;
    IFM_1000_T: i32 = 16;
    IFM_100_TX: i32 = 6;
    IFM_10_T: i32 = 3;
    IFM_FDX: i32 = 0x0010_0000;
    IFM_HDX: i32 = 0x0020_0000;
    IFM_FLOW: i32 = 0x0040_0000;
    IFM_AVALID: i32 = 1;
    IFM_ACTIVE: i32 = 2;
    IFF_UP: u16 = 1;
    IFF_PROMISC: u16 = 0x100;
    IFF_RUNNING: u16 = 0x40;
    EINVAL: i32 = 22;
    E2BIG: i32 = 7;
    EFAULT: i32 = 14;
}
