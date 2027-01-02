//! Direct scanout waits on a separate IOKit connection so the drawing
//! connection remains available for exclusive buffer mappings.
#![forbid(unsafe_code)]

const DIRECT_SCANOUT: u32 = 21;
const ABORTED: u32 = 0xe000_02eb;
const OPEN: i32 = -1;

pub(crate) const DONE: u32 = 0;
pub(crate) const LATER: u32 = 1;
pub(crate) const FAILED: u32 = 2;

pub(crate) trait Connection {
    fn scalar(&self, selector: u32, input: &[u64], output: &mut [u64]) -> i32;
    fn pause(&self, microseconds: u32);

    fn follow(&self, mut draw: impl FnMut(u32, u32) -> u32) -> i32 {
        // No display change uses UINT32_MAX. Only suppress the change
        // that actually failed, separately for the two displays.
        let mut failed = [u64::from(u32::MAX); 2];
        loop {
            let mut out = [0; 3];
            let status = self.scalar(DIRECT_SCANOUT, &[8, 0, failed[0], failed[1]], &mut out);
            if status as u32 == ABORTED {
                continue;
            }
            if status != 0 || out[0] > 1 {
                return status;
            }
            match draw(out[0] as u32, out[1] as u32) {
                LATER => self.pause(2_000),
                FAILED => failed[out[0] as usize] = out[2],
                _ => {}
            }
        }
    }

    fn handoff(
        &self,
        drawn: i32,
        surface: u32,
        buffer: u32,
        job: u64,
        display: u32,
        holds: &mut u32,
    ) -> u32 {
        // An open desktop draw left the buffer and its history untouched.
        let untouched = drawn == OPEN;
        if !untouched {
            *holds = 0;
        }
        let input = [
            if drawn == 1 { 1 } else { 2 },
            surface.into(),
            buffer.into(),
            if drawn == 1 { job } else { untouched.into() },
            display.into(),
        ];
        let status = self.scalar(DIRECT_SCANOUT, &input, &mut []);
        if untouched {
            LATER
        } else if drawn != 1 {
            FAILED
        } else if status == 0 {
            DONE
        } else {
            LATER
        }
    }
}
