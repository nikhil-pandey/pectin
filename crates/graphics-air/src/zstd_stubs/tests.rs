//! LLVM stub workload from tests/graphics/zstd_parity.c at 8b9bac3b.
#![forbid(unsafe_code)]

use super::*;

#[test]
fn unsupported_zstd_preserves_buffers_and_reports_failure() {
    assert!(ZSTD_createCCtx().is_null());
    let mut value = 0x5a_u8;
    for (size, context) in [(0, null_mut()), (1, (&raw mut value).cast())] {
        assert_eq!(ZSTD_freeCCtx(context), 0);
        assert_eq!(
            ZSTD_CCtx_setParameter(context, i32::MAX, i32::MIN),
            usize::MAX
        );
        assert_eq!(
            ZSTD_compress2(context, context, size, context, size),
            usize::MAX
        );
        assert_eq!(ZSTD_decompress(context, size, context, size), usize::MAX);
        assert_eq!(value, 0x5a);
    }

    assert_eq!(ERROR_NAME, c"zstd not available (Metal plug-in build)");
    for i in 0..1024 {
        for n in [i, usize::MAX - i] {
            let bound = (n as u128 + n as u128 / 256 + 64) as usize;
            assert_eq!(ZSTD_compressBound(n), bound);
            assert_eq!(ZSTD_isError(n), u32::from(usize::MAX - n < 119));
            assert_eq!(ZSTD_getErrorName(n), ERROR_NAME.as_ptr());
        }
    }
}
