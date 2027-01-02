//! The reference values use ordinary complex arithmetic independent of BLAS.
use crate::process;

const COUNT: usize = 256;
const CALLS: usize = 200;
const SIDE: usize = 32;

type Double = [f64; 2];
type Single = [f32; 2];

fn multiply([a, b]: Double, [x, y]: Double) -> Double {
    [a * x - b * y, a * y + b * x]
}

fn near([a, b]: Double, [x, y]: Double, error: f64) -> bool {
    (a - x).hypot(b - y) <= error * (1.0 + x.hypot(y))
}

pub(super) fn scale() -> i32 {
    let alpha = [0.5, -1.25];
    let input = |i: usize| [i as f64, -(3.0 * i as f64)];
    let mut x = std::array::from_fn(input);
    accelerate::scale(&alpha, &mut x);
    for (i, &actual) in x.iter().enumerate() {
        if !near(actual, multiply(alpha, input(i)), 1e-14) {
            return 1;
        }
    }
    0
}

pub(super) fn products() -> i32 {
    let alpha = [2.0, 1.0];
    let beta = [2.0, 1.0];
    let u = std::array::from_fn(|i| [i as f32, 0.5]);
    let v = std::array::from_fn(|i| [3.0, -(i as f32)]);
    let x = u.map(|value| value.map(f64::from));
    let y = v.map(|value| value.map(f64::from));
    let mut a = [[0.0; 2]; SIDE * SIDE];
    let mut b = [[0.0; 2]; SIDE * SIDE];
    accelerate::double_product(&alpha, &x, &y, &mut a);
    accelerate::single_product(&beta, &u, &v, &mut b);
    for i in 0..SIDE * SIDE {
        let want = multiply(multiply(alpha, x[i % SIDE]), y[i / SIDE]);
        if !near(a[i], want, 1e-13) || !near(b[i].map(f64::from), want, 1e-5) {
            return 1;
        }
    }
    0
}

pub(super) fn time() -> i32 {
    // Unit magnitude without the special case where BLAS can skip multiplying by one.
    let alpha = [0.6, 0.8];
    let mut x = std::array::from_fn(|i| [(i + 1) as f64, 0.0]);
    let start = process::now();
    for _ in 0..CALLS {
        accelerate::scale(&alpha, &mut x);
    }
    process::blas_time((process::now() - start) / CALLS as f64 / COUNT as f64);
    process::flush();
    0
}

mod accelerate {
    #![allow(unsafe_code, reason = "Accelerate CBLAS complex array ABI")]

    use super::{COUNT, Double, SIDE, Single};

    const COLUMN_MAJOR: i32 = 102;
    const N: i32 = SIDE as i32;

    // SAFETY: vecLib/cblas_new.h and lapack_version.h with ACCELERATE_NEW_LAPACK
    // use 32-bit dimensions and the $NEWLAPACK symbols. Complex values are
    // consecutive real and imaginary components, passed only by pointer.
    #[link(name = "Accelerate", kind = "framework")]
    unsafe extern "C" {
        #[link_name = "cblas_zscal$NEWLAPACK"]
        fn cblas_zscal(count: i32, alpha: &Double, x: *mut Double, inc_x: i32);
        #[link_name = "cblas_zgeru$NEWLAPACK"]
        fn cblas_zgeru(
            order: i32,
            rows: i32,
            columns: i32,
            alpha: &Double,
            x: *const Double,
            inc_x: i32,
            y: *const Double,
            inc_y: i32,
            a: *mut Double,
            stride: i32,
        );
        #[link_name = "cblas_cgeru$NEWLAPACK"]
        fn cblas_cgeru(
            order: i32,
            rows: i32,
            columns: i32,
            alpha: &Single,
            x: *const Single,
            inc_x: i32,
            y: *const Single,
            inc_y: i32,
            a: *mut Single,
            stride: i32,
        );
    }

    pub(super) fn scale(alpha: &Double, x: &mut [Double; COUNT]) {
        // SAFETY: COUNT complex doubles of exclusive storage at unit stride.
        unsafe { cblas_zscal(COUNT as i32, alpha, x.as_mut_ptr(), 1) }
    }

    pub(super) fn double_product(
        alpha: &Double,
        x: &[Double; SIDE],
        y: &[Double; SIDE],
        a: &mut [Double; SIDE * SIDE],
    ) {
        // SAFETY: Two live length-N vectors and an independent N by N output.
        unsafe {
            cblas_zgeru(
                COLUMN_MAJOR,
                N,
                N,
                alpha,
                x.as_ptr(),
                1,
                y.as_ptr(),
                1,
                a.as_mut_ptr(),
                N,
            )
        }
    }

    pub(super) fn single_product(
        alpha: &Single,
        x: &[Single; SIDE],
        y: &[Single; SIDE],
        a: &mut [Single; SIDE * SIDE],
    ) {
        // SAFETY: The single-precision buffers have the same shape and stride.
        unsafe {
            cblas_cgeru(
                COLUMN_MAJOR,
                N,
                N,
                alpha,
                x.as_ptr(),
                1,
                y.as_ptr(),
                1,
                a.as_mut_ptr(),
                N,
            )
        }
    }
}
