//! Binning commands. Fields and opcodes follow Mesa 26.3.2
//! src/broadcom/cle/v3d_packet.xml for V3D 7.1. Packet ordering follows
//! v3dvx_cmd_buffer.c via mfv3d_job.c. See third_party/licenses/mesa.txt.

use core::mem::MaybeUninit;

pub(crate) struct Commands<'a> {
    bytes: &'a mut [MaybeUninit<u8>],
    pub offset: usize,
    pub failed: bool,
}

impl<'a> Commands<'a> {
    pub(crate) fn new(bytes: &'a mut [MaybeUninit<u8>], offset: u32) -> Self {
        Self {
            bytes,
            offset: offset as usize,
            failed: false,
        }
    }

    // Like mf_cl_reserve, a failed packet leaves the cursor in place. A
    // smaller packet that follows it can still fit, but the job has failed.
    pub(super) fn emit(&mut self, packet: &[u8]) {
        let end = self.offset + packet.len();
        let Some(out) = self.bytes.get_mut(self.offset..end) else {
            self.failed = true;
            return;
        };
        out.write_copy_of_slice(packet);
        self.offset = end;
    }

    pub(super) fn align_state(&mut self) -> u32 {
        let padding = self.offset.wrapping_neg() & 31;
        self.emit(&[0; 31][..padding]);
        self.offset as u32
    }

    pub(crate) fn prologue(
        &mut self,
        width: u32,
        height: u32,
        tile_w: u32,
        tile_h: u32,
        layers: u32,
    ) {
        let [w0, w1] = (width.wrapping_sub(1) as u16).to_le_bytes();
        let [h0, h1] = (height.wrapping_sub(1) as u16).to_le_bytes();
        // The two tile dimensions are encoded as log2(size / 8).
        let size = ((tile_h.trailing_zeros() - 3) << 3) | (tile_w.trailing_zeros() - 3);
        self.emit(&[119, (layers - 1) as u8]); // NUMBER_OF_LAYERS
        self.emit(&[120, 0, size as u8, 0, 0, w0, w1, h0, h1]); // TILE_BINNING_MODE_CFG
        self.emit(&[19]); // FLUSH_VCD_CACHE
        self.emit(&[92, 0, 0, 0, 0]); // OCCLUSION_QUERY_COUNTER, disable counting
        self.emit(&[6]); // START_TILE_BINNING
    }

    pub(crate) fn return_from_sub_list(&mut self) {
        self.emit(&[18]);
    }

    #[cfg(any(native_device_test, not(test)))]
    pub(crate) fn branch_to_sub_list(&mut self, address: u32) {
        let [a, b, c, d] = address.to_le_bytes();
        self.emit(&[17, a, b, c, d]);
    }
}
