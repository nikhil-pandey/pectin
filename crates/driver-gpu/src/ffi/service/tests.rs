//! Existing service cases from tests/drivers/gpu_service_test.cpp at 25bb6a18.
use super::{Object, create, prepare};
use crate::service::{Claim, Publication, open};
use core::cell::Cell;
use core::mem::MaybeUninit;
use core::ptr;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fail {
    Object,
    Initialize,
    Attach,
    Start,
    None,
}

#[test]
fn service_class_and_clients() {
    let base = [0u64, 0, 0, 0, 0, 0, 92, 0, 0, 0];
    let mut copy = [0u64; 10];
    let mut methods = ptr::null_mut();
    let table = copy.as_mut_ptr();
    for fail in [true, false] {
        // SAFETY: The two complete tables are disjoint. The fixture keeps the
        // copy alive for every client and overrides a single valid method.
        let prepared = unsafe {
            prepare(
                &mut methods,
                base.as_ptr(),
                8,
                |bytes| {
                    assert_eq!(bytes, 80);
                    if fail { ptr::null_mut() } else { table.cast() }
                },
                |slots| slots.add(3).write(71),
            )
        };
        assert_eq!(prepared, !fail);
        assert_eq!(methods.is_null(), fail);
    }
    assert_eq!(base[5], 0);

    let mut parent = 0u64;
    let provider: Object = (&raw mut parent).cast();
    let storage = [0u64; 9];
    let meta = storage.as_ptr().cast();
    let mut object = [0u64; 64];
    let client: Object = object.as_mut_ptr().cast();
    assert_eq!(
        open(
            provider,
            None,
            || unreachable!(),
            |_| unreachable!(),
            |_, _| unreachable!(),
            |_, _| unreachable!(),
            |_| unreachable!()
        ),
        0xe000_02c2_u32 as i32
    );
    for fail in [
        Fail::Object,
        Fail::Initialize,
        Fail::Attach,
        Fail::Start,
        Fail::None,
    ] {
        let mut reply = MaybeUninit::new(provider);
        let constructed = Cell::new(0u32);
        let initialized = Cell::new(0u32);
        let attached = Cell::new(0u32);
        let mut started = 0;
        let mut released = 0;
        let result = open(
            provider,
            Some(&mut reply),
            || {
                // SAFETY: The fixture supplies aligned 512-byte storage,
                // initialized before use. The constructor observes zeroing
                // before the live table address is stored in the first word.
                unsafe {
                    create(
                        meta,
                        methods,
                        512,
                        |bytes| {
                            assert_eq!(bytes, 512);
                            client.cast::<u8>().write_bytes(0x66, bytes);
                            if fail == Fail::Object {
                                ptr::null_mut()
                            } else {
                                client
                            }
                        },
                        |memory, class| {
                            assert_eq!((memory, class), (client, meta));
                            assert!(
                                core::slice::from_raw_parts(client.cast::<u8>(), 512)
                                    .iter()
                                    .all(|&byte| byte == 0)
                            );
                            constructed.set(constructed.get() + 1);
                        },
                        |class| {
                            assert_eq!(class, meta);
                            let slots = client.cast::<*const u64>().read();
                            assert_eq!(slots, table.add(2).cast_const());
                            assert_eq!((slots.add(3).read(), slots.add(4).read()), (71, 92));
                        },
                    )
                }
            },
            |node| {
                assert_eq!((node, constructed.get()), (client, 1));
                initialized.set(initialized.get() + 1);
                fail != Fail::Initialize
            },
            |node, parent| {
                assert_eq!((node, parent, initialized.get()), (client, provider, 1));
                attached.set(attached.get() + 1);
                fail != Fail::Attach
            },
            |node, parent| {
                assert_eq!((node, parent, attached.get()), (client, provider, 1));
                started += 1;
                fail != Fail::Start
            },
            |node| {
                assert_eq!(node, client);
                released += 1;
            },
        );
        let (constructed, initialized, attached) =
            (constructed.get(), initialized.get(), attached.get());
        assert_eq!(constructed, u32::from(fail != Fail::Object));
        assert_eq!(initialized, constructed);
        assert_eq!(attached, u32::from(fail >= Fail::Attach));
        assert_eq!(started, u32::from(fail >= Fail::Start));
        // SAFETY: The reply was initialized to a sentinel before the call.
        let reply = unsafe { reply.assume_init() };
        if fail == Fail::None {
            assert_eq!((released, result, reply), (0, 0, client));
        } else {
            assert_eq!((released, reply), (constructed, provider));
            let expected = if fail == Fail::Object {
                0xe000_02bdu32
            } else {
                0xe000_02bcu32
            };
            assert_eq!(result, expected as i32);
        }
    }
}

#[test]
fn publication() {
    let mut parent = 0u64;
    let provider: Object = (&raw mut parent).cast();
    for ok in [false, true] {
        let entry = Publication::new();
        let mut calls = 0;
        let node = if ok { provider } else { ptr::null_mut() };
        for _ in 0..2 {
            let success = match entry.claim() {
                Claim::Build => {
                    assert!(entry.current().is_null());
                    assert_eq!(entry.claim(), Claim::Unavailable);
                    calls += 1;
                    entry.finish(node);
                    !node.is_null()
                }
                Claim::Published => true,
                Claim::Unavailable => false,
            };
            assert_eq!(success, ok);
        }
        assert_eq!((calls, entry.current()), (1, node));
    }
}
