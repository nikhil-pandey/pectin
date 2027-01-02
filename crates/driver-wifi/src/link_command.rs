//! SDPCM control requests from ControlLink::exchange at e696f017.
#![forbid(unsafe_code)]

#[cfg(not(native_wifi_cpp))]
use crate::control as profile;
use crate::control::HEADER;
#[cfg(native_wifi_cpp)]
use crate::link_host::frames as profile;
use crate::station::copy_field;
use core::ffi::CStr;
use core::mem::MaybeUninit;

const MAX: usize = 2048;
const PAYLOAD: usize = HEADER + 16;

pub(super) struct Command<'a> {
    pub code: u32,
    pub name: Option<&'a CStr>,
    pub set: bool,
    pub bytes: usize,
    pub allow_short: bool,
}

impl Command<'_> {
    fn name_bytes(&self) -> &[u8] {
        self.name.map_or(&[], CStr::to_bytes_with_nul)
    }

    pub fn fits(&self, selector: usize) -> bool {
        self.bytes <= MAX && self.name_bytes().len() <= MAX - self.bytes && selector <= self.bytes
    }

    pub fn erase_after_write(&self) -> bool {
        self.code == 268 || self.name_bytes() == b"wsec_key\0"
    }

    /// A get copies only the selector into the zero-initialized request.
    /// A set supplies exactly the declared payload length.
    pub fn prepare(
        &self,
        frame: &mut [MaybeUninit<u8>],
        sequence: u8,
        request: u16,
        input: &[u8],
    ) -> Option<usize> {
        let name = self.name_bytes();
        let size = PAYLOAD + name.len() + self.bytes;
        let padded = if size > 512 {
            (size + 511) & !511
        } else {
            (size + 3) & !3
        };
        let frame = frame.get_mut(..padded)?;
        let (sdpcm, rest) = frame.split_at_mut_checked(HEADER)?;
        let (bcdc, rest) = rest.split_at_mut_checked(16)?;
        let (label, rest) = rest.split_at_mut_checked(name.len())?;
        let (data, padding) = rest.split_at_mut_checked(input.len())?;
        let mut header = [0; HEADER];
        profile::pack_header(&mut header, size as u16, sequence);
        copy_field(sdpcm, &header);
        let payload = (name.len() + self.bytes) as u32;
        copy_field(
            bcdc,
            &profile::pack_bcdc(self.code, payload, request, self.set),
        );
        copy_field(label, name);
        copy_field(data, input);
        copy_field(padding, &[0; 2560]);
        Some(padded)
    }

    /// The driver retains the firmware status on a rejected response.
    pub fn accepted(&self, message: &[u8], request: u16, status: &mut u32) -> bool {
        #[cfg(native_wifi_cpp)]
        {
            profile::match_bcdc(message, self.code, request, status) && *status == 0
        }
        #[cfg(not(native_wifi_cpp))]
        {
            let Some((reported, matched)) = profile::match_bcdc(message, self.code, request) else {
                return false;
            };
            *status = reported;
            matched && reported == 0
        }
    }

    pub fn copy_reply(&self, message: &[u8], output: &mut [MaybeUninit<u8>]) -> Option<u32> {
        let body = message.get(16..)?;
        if body.is_empty() || (body.len() < self.bytes && !self.allow_short) {
            return None;
        }
        copy_field(output, body);
        if let Some(terminator) = output.get_mut(body.len()) {
            terminator.write(0);
        }
        Some(body.len().min(self.bytes) as u32)
    }
}
