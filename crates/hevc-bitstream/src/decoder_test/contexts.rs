//! H.265 9.3.2.2 with one scalar state per table row. Read the HM values
//! independently of the decoder's compile-time parser and FIFO writer.
#![forbid(unsafe_code)]

pub(super) fn commands(column: usize, qp: i32) -> [u64; 40] {
    let mut words = [0; 40];
    for (i, word) in words[..39].iter_mut().enumerate() {
        *word = 0x1000 + 4 * i as u64;
    }
    let table = include_str!("../../../../media/hevc/lib/cabac.h");
    let seeds = table.lines().filter_map(|line| {
        let row = line.trim_start().strip_prefix('{')?.split_once('}')?.0;
        Some(
            row.split(',')
                .nth(column)
                .unwrap()
                .trim()
                .parse::<i32>()
                .unwrap(),
        )
    });
    let mut count = 0;
    for seed in seeds {
        let slope = 5 * (seed / 16 - 9);
        let intercept = 8 * (seed % 16 - 2);
        let pre = ((slope * qp.clamp(0, 51)).div_euclid(16) + intercept).clamp(1, 126);
        // Distance from the midpoint gives both the state and the MPS bit.
        let state = (2 * pre - 127).unsigned_abs() - u32::from(pre < 64);
        words[count / 4] |= u64::from(state) << (32 + 8 * (count % 4));
        count += 1;
    }
    assert_eq!(count, 154);
    words[39] = 0x0001_4500_0000_0068;
    words
}
