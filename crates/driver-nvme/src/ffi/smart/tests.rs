//! SMART request cases from tests/drivers/nvme_host_test.cpp at bd8b3bac.
use super::{Arguments, Read, Request, decode};
use core::ptr;

fn request(
    selector: u32,
    wake: u32,
    scalar: Option<&u64>,
    input: &[u8],
    output: Option<&mut u64>,
) -> (i32, Request) {
    let args = Arguments {
        async_wake_port: wake,
        scalar_input: scalar.map_or(ptr::null(), ptr::from_ref),
        scalar_input_count: u32::from(scalar.is_some()),
        structure_input: if input.is_empty() {
            ptr::null()
        } else {
            input.as_ptr()
        },
        structure_input_size: input.len() as u32,
        scalar_output_count: u32::from(output.is_some()),
        scalar_output: output.map_or(ptr::null_mut(), ptr::from_mut),
        ..Arguments::default()
    };
    let mut result = Request {
        destination: 0,
        size: 0,
        read: Read::BadArgument,
    };
    // SAFETY: Each scalar, output and packed input is borrowed for the call.
    // The declared lengths match the borrows and the result is a local record.
    let status = unsafe { decode(selector, &args, &mut result) };
    (status, result)
}

#[test]
fn smart_requests() {
    const BAD_ARGUMENT: i32 = 0xe000_02c2u32 as i32;
    const UNSUPPORTED: i32 = 0xe000_02c7u32 as i32;
    let address = 0x1234_5678_3456_7890u64;
    assert_eq!(request(0, 0, None, &[], None).0, BAD_ARGUMENT);
    let (status, read) = request(0, 0, Some(&address), &[], None);
    assert_eq!((status, read.size, read.destination), (0, 512, address));
    assert!(matches!(read.read, Read::Health));
    assert_eq!(request(4, 0, Some(&address), &[], None).0, UNSUPPORTED);
    assert_eq!(request(0, 1, Some(&address), &[], None).0, BAD_ARGUMENT);
    let mut output = 0;
    let (status, read) = request(18, 0, None, &[], Some(&mut output));
    assert_eq!(status, 0);
    assert!(matches!(read.read, Read::Warning));

    #[repr(align(8))]
    struct Packed([u8; 17]);
    let mut bytes = Packed([0; 17]);
    let input = &mut bytes.0[1..];
    input[..8].copy_from_slice(&address.to_le_bytes());
    let packed = |selector, input: &[u8]| request(selector, 0, None, input, None);
    let (status, read) = packed(1, &input[..12]);
    assert_eq!((status, read.destination, read.size), (0, address, 4096));
    assert!(matches!(read.read, Read::Controller));
    input[8] = 1;
    let (status, read) = packed(1, &input[..12]);
    assert_eq!(status, 0);
    assert!(matches!(read.read, Read::FirstNamespace));
    input[8] = 2;
    assert_eq!(packed(1, &input[..12]).0, UNSUPPORTED);
    assert_eq!(packed(5, &input[..12]).0, BAD_ARGUMENT);
    let (status, read) = packed(5, input);
    assert_eq!((status, read.size), (0, 4));
    input[12] = 127;
    let (status, read) = packed(5, input);
    assert_eq!((status, read.size, read.destination), (0, 512, address));
    assert!(matches!(read.read, Read::Health));
    input[12] = 128;
    assert_eq!(packed(5, input).0, BAD_ARGUMENT);
    input[12..].fill(255);
    assert_eq!(packed(5, input).0, BAD_ARGUMENT);
    input[8] = 3;
    assert_eq!(packed(5, input).0, UNSUPPORTED);
    input.fill(0);
    assert_eq!(packed(1, input).0, BAD_ARGUMENT);
    assert_eq!(packed(1, &input[..12]).0, BAD_ARGUMENT);
}
