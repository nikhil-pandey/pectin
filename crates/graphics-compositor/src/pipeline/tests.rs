//! Pipeline compilation and cache workloads from get_pipe in mfws.c at 63519a1.
use super::{CacheSlot, cached_pipeline};
use std::collections::{BTreeMap, BTreeSet};

// The original cache has 1024 slots. Select free indices by ordered lookup
// so the expectation does not repeat the implementation's linear probe.
#[test]
fn cache_wraps_and_remembers_successes_and_failures() {
    let mut slots = [const {
        CacheSlot {
            tried: false,
            ok: false,
            key: 0,
        }
    }; 1024];
    let mut free: BTreeSet<u32> = (0..1024).collect();
    let mut seen = BTreeMap::new();
    let mut expected = [(false, false, 0); 1024];
    let mut compilations = 0;
    let mut calls = 0;
    let mut check = |key: u64, success: bool| {
        let mut fresh = None;
        if !seen.contains_key(&key) && !free.is_empty() {
            let start = (key.wrapping_mul(11_400_714_819_323_198_485) >> 54) as u32;
            let index = *free.range(start..).next().or_else(|| free.first()).unwrap();
            free.remove(&index);
            seen.insert(key, success.then_some(index));
            expected[index as usize] = (true, success, key);
            fresh = Some(index);
        }

        let before = compilations;
        let found = cached_pipeline(&mut slots, key, |index, plan| {
            assert_eq!(Some(index), fresh, "key {key:#x}");
            assert_eq!(plan.components, [2, 4, 4]);
            // The old pipeline.h compiler IDs. The one-pass key must match
            // in full. MRT takes priority over ordinary XR and blending.
            let target = match (key, key >> 41 & 1, key >> 26 & 1, key >> 25 & 1) {
                (0x1000_0000_0000_0000, ..) => 4,
                (_, 1, ..) => 3,
                (_, _, 1, _) => 2,
                (_, _, _, 1) => 1,
                _ => 0,
            };
            assert_eq!(plan.target as u8, target, "key {key:#x}");
            compilations += 1;
            success
        });
        assert_eq!(found, seen.get(&key).copied().flatten(), "key {key:#x}");
        assert_eq!(compilations, before + u32::from(fresh.is_some()));
        for (i, slot) in slots.iter().enumerate() {
            assert_eq!(
                (slot.tried, slot.ok, slot.key),
                expected[i],
                "key {key:#x}, slot {i}"
            );
        }
        calls += 1;
    };

    // First four keys hashing to 1023. Invert the result on each hit.
    for (i, key) in [987, 1974, 2584, 3571].into_iter().enumerate() {
        check(key, i % 2 == 1);
        check(key, i % 2 == 0);
    }
    for flags in 0..8 {
        let key = ((flags & 3) << 25) | ((flags >> 2) << 41);
        check(key, true);
        check(key | (1 << 60), true);
    }
    for key in 0..2048 {
        check(key, key % 5 != 1);
    }
    for key in (1..=2048).rev() {
        check(key - 1, key % 5 == 2);
    }
    check(u64::MAX, true);
    assert_eq!(compilations, 1024);
    assert_eq!(calls, 4121);
}
