//! Template length, cache-hit and failure traces.
use super::*;

pub(crate) fn templates() {
    use Step::*;
    let max = 8 << 20;
    let header = Header::store(1, max - 1, 32).unwrap();
    assert_eq!(header.lengths(), [1, max - 1]);
    assert_eq!((header.varyings, header.reserved), (32, 0));
    assert!(Header::store(1, max, 32).is_none());
    for flags in 0..512 {
        let header = Header {
            vertex: if flags & 1 != 0 { 0 } else { 41 },
            fragment: if flags & 2 != 0 { 0 } else { 59 },
            varyings: if flags & 4 != 0 { 33 } else { 32 },
            reserved: if flags & 8 != 0 { 0 } else { u32::MAX },
        };
        let payload = (header.vertex + header.fragment) as usize + usize::from(flags & 16 != 0);
        let failures = flags >> 7;
        let mut steps = Vec::new();
        let ok = header.restore(
            payload,
            if flags & 32 != 0 { 4 } else { 0 },
            if flags & 64 != 0 { 0 } else { 4 },
            |step| {
                assert!(steps.len() < 3);
                steps.push(step);
                failures & (1 << step as u8) == 0
            },
        );
        if flags & (1 | 2 | 4 | 16 | 32 | 64) != 0 {
            assert!(!ok && steps.is_empty());
            continue;
        }
        assert_eq!(steps[0], Copy);
        assert_eq!(ok, failures == 0);
        if failures & 1 == 0 {
            assert_eq!(steps[1], Clone);
        }
        if !ok {
            assert_eq!(steps.last(), Some(&Reset));
        }
        assert_eq!(steps.len(), if failures == 2 { 3 } else { 2 });
    }
    for flags in 0..32 {
        let hit = flags & 1 != 0;
        let cacheable = flags & 2 != 0;
        let failures = (flags >> 2) << PackVertex as u8;
        let mut steps = Vec::new();
        let ok = finish(hit, cacheable, |step| {
            assert!(steps.len() < 3);
            steps.push(step);
            failures & (1 << step as u8) == 0
        });
        assert_eq!(ok, hit || flags & 12 == 0);
        if hit {
            assert_eq!(steps, [Release]);
            continue;
        }
        assert_eq!(steps[0], PackVertex);
        assert_eq!(
            steps.len(),
            if flags & 4 != 0 {
                1
            } else if ok && cacheable {
                3
            } else {
                2
            }
        );
        if flags & 4 == 0 {
            assert_eq!(steps[1], PackFragment);
        }
        if ok && cacheable {
            assert_eq!(steps[2], Store);
        }
    }
}
