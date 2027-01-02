//! Desktop fills, Dock, banners and widget edges from tests/graphics/test_desktop.c at 0b0f89f6.
use super::{Action, Area, Bitmap, DesktopLayer, desktop_action};
use core::ptr::{null, null_mut};

#[test]
fn desktop_and_offscreen_placement() {
    let empty = Bitmap {
        base: null_mut(),
        pitch: 0,
        length: 0,
        width: 0,
        height: 0,
        format: 0,
    };
    let mut layer = DesktopLayer {
        target: Bitmap {
            width: 1920,
            height: 1080,
            format: 80,
            ..empty
        },
        source: empty,
        area: Area {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        },
        x: 0,
        y: 0,
        samples: 0,
        bound: false,
        surface: false,
        origin: false,
        quad: false,
        shader: c"Xhfcx".as_ptr(),
    };
    macro_rules! expect {
        ($action:ident) => {
            // SAFETY: Every shader below is a static C string or null.
            assert_eq!(unsafe { desktop_action(&layer) }, Action::$action);
        };
    }
    expect!(Fill);
    layer.origin = true;
    layer.x = 100;
    expect!(Skip);

    layer.bound = true;
    layer.shader = c"TcimXhfc_Isrc".as_ptr();
    layer.source = Bitmap {
        width: 1536,
        height: 128,
        ..empty
    };
    // A blank texture cannot authorize painting a synthetic background.
    expect!(Skip);
    layer.samples = 32;
    expect!(Skip);
    let mut sample = 0;
    layer.source.base = &raw mut sample;
    expect!(Image);

    layer.shader = c"TmuaXhfc_IsrcFx".as_ptr();
    layer.source.width = 448;
    layer.source.height = 192;
    layer.area = Area {
        x: 100,
        y: 50,
        width: 448,
        height: 192,
    };
    // A populated texture with the old banner signature is ordinary content.
    expect!(Image);
    layer.source.height = 256;
    expect!(Image);
    layer.shader = c"glass_background".as_ptr();
    expect!(Skip);
    layer.shader = null();
    layer.source.width = 164;
    layer.source.height = 360;
    layer.x = 12;
    expect!(Skip);
    layer.x = 13;
    expect!(Image);
    layer.target.width = 1023;
    layer.origin = false;
    expect!(Skip);
    layer.quad = true;
    expect!(Image);
    layer.source.width = 32;
    layer.source.height = 32;
    layer.source.format = 80;
    expect!(Skip);
    layer.surface = true;
    expect!(Image);
}
