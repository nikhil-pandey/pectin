//! Console cases from tests/drivers/header_tree_native.cpp at 1d1bf1e6.
use super::{Boot, inspect};
use crate::console::{Route, route};
use pectin_platform_firmware::{Properties, Tree};

pub(crate) fn check_console(bytes: &[u8], case: &str) {
    let tree = Tree::from_bytes(bytes).unwrap();
    let selected = route(&tree);
    let expected = match case {
        "debug" => Route::Header,
        "disabled" => Route::Silent,
        _ => Route::Debug,
    };
    assert_eq!(selected, expected);
    if !matches!(case, "on" | "debug" | "disabled") {
        return;
    }

    // The firmware loader hands Stage 1 an eight-byte-aligned tree. Preserve
    // that guarantee independently of the allocator's alignment for Vec<u8>.
    let mut storage = std::vec![0u8; bytes.len() + 7];
    let offset = storage.as_ptr().align_offset(8);
    let data = &mut storage[offset..offset + bytes.len()];
    data.copy_from_slice(bytes);
    let args = tree.get(c"/chosen", c"bootargs").unwrap();
    assert!(args.len() > 72);
    let begin = args.as_ptr().addr() - bytes.as_ptr().addr();
    let end = begin + args.len() - 1;
    let limit = data.as_ptr().addr() + bytes.len();
    #[allow(
        unsafe_code,
        reason = "exercise the exact pre-MMU pointer and limit checks"
    )]
    let read = |data: &[u8], bound| {
        assert!(bound <= data.as_ptr().addr() + data.len());
        // SAFETY: The aligned, initialized tree is borrowed for the entire
        // call. The function checks every read against the supplied bound.
        unsafe { inspect(data.as_ptr(), bound) }
    };
    let silent = Route::Silent;
    assert_eq!(
        read(data, limit),
        Boot {
            route: selected,
            requests: 0
        }
    );
    assert_eq!(read(data, limit - 1).route, silent);
    let mut check = |text: &str, route: Route, requests| {
        assert!(text.len() < args.len());
        data[begin..end].fill(b' ');
        data[begin..begin + text.len()].copy_from_slice(text.as_bytes());
        assert_eq!(read(data, limit), Boot { route, requests }, "{text}");
    };
    let verbose = u64::from(selected != silent);
    check(
        "root=PARTUUID=11111111-2222-3333-4444-555555555555",
        silent,
        0,
    );
    check("quiet console=tty1 serial=3", silent, 0);
    check("xconsole=serial0,115200 console=serial0,1152000", silent, 0);
    check("console=serial0,9600", silent, 0);
    check("quiet\tconsole=serial0,115200 console=tty1", selected, 0);
    check("console=serial0,115200 quietish", selected, verbose);
    for (name, uart) in [("ttyAMA10", Route::Debug), ("ttyAMA0", Route::Header)] {
        let route = if selected == uart { uart } else { silent };
        check(
            &std::format!("console={name},115200"),
            route,
            u64::from(selected == uart),
        );
    }
    check("console=serial0,115200", selected, verbose);
    check("-v", silent, 2);
    check("-V -verbose x-v -v=1 serial=3", silent, 0);
    check("console=serial0,115200 quiet\t-v -v", selected, 2);
    check("-v\r\nconsole=serial0,115200", selected, 2);
    check("console=serial0,115200 -v", selected, 2);
    check("-v console=tty1", silent, 2);
    data[begin + 3] = 0;
    assert_eq!(read(data, limit).requests, 0);
    data[begin + 3] = b'c';
    data[end] = b'x';
    assert_eq!(
        read(data, limit),
        Boot {
            route: silent,
            requests: 0
        }
    );
}
