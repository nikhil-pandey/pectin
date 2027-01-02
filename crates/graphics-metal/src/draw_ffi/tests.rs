//! QuartzCore workloads from tests/graphics/test_{blend,image_inputs,fragment_inputs}.c at 0b0f89f6.
use super::{blend, fragment, requires_air};
use crate::draw::{Blend, Fragment, classify};
use crate::uniform::Fields;
use crate::vertex::half;
use crate::window::{sdf_output, source_over, textured};

#[test]
fn sdf_blending() {
    // QuartzCore uses source-over inside segmented controls and writes other
    // fields without blending. Both feed a glass pass.
    let over = source_over([1, 5, 0, 1, 5, 0]);
    assert!(over);
    let none = Blend::None as i32;
    let sdf = Blend::Sdf as i32;
    assert!(sdf_output(none, true, over, true, true));
    assert!(sdf_output(none, false, false, true, true));
    assert!(sdf_output(sdf, false, false, true, true));
    assert!(!sdf_output(sdf, true, over, true, true));
    assert!(!sdf_output(none, true, over, false, true));
    assert!(!sdf_output(none, true, over, true, false));
    assert!(!sdf_output(none, true, false, true, true));
    assert!(!source_over([1, 1, 0, 1, 5, 0]));
    assert!(!source_over([1, 5, 0, 1, 1, 0]));
    assert!(!source_over([1, 5, 1, 1, 5, 0]));
    assert!(!source_over([1, 5, 0, 1, 5, 1]));
}

#[test]
fn blend_tokens_and_functions() {
    let shader = |name: &[u8]| classify(b"Vfx", name, true, false, true, false).blend;
    assert!(fragment::blend_function(61) == Blend::Add);
    assert!(shader(b"BadcXhfcu") == Blend::Add);
    assert!(fragment::blend_function(63) == Blend::None);
    assert!(shader(b"Bxxx") == Blend::None);
    let blends = [
        (43, b"Bvcm"),
        (58, b"Bdfu"),
        (32, b"Bcdg"),
        (30, b"Bdrk"),
        (61, b"Badc"),
        (26, b"Bpld"),
    ];
    for (index, (function, token)) in blends.into_iter().enumerate() {
        assert_eq!(fragment::blend_function(function) as usize, index + 1);
        assert_eq!(fragment::blend_name(&token[1..]) as usize, index + 1);
    }
}

#[test]
fn packed_and_extended_color() {
    assert_eq!(blend::add_channels(0x10ef4580, 0xf501137f), 0xfff058ff);
    // Exact binary16 encodings of 1.5, 0, -0.5 and 0.75.
    let mut dst = [0x3e00, 0, 0xb800, 0x3a00];
    let value = |bits| f64::from(half(bits, true));
    blend::add_extended(&mut dst, &[2.0, 1.25, 0.25, 0.5], 15);
    assert_eq!(dst.map(value), [1.6591796875, 1.25, -0.25, 1.0]);
    blend::add_extended(&mut dst, &[1.0, 2.0, 1.0, -3.0], 5);
    assert_eq!(dst.map(value), [1.6591796875, 1.818359375, -0.25, 0.0]);

    let matrix = [
        0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, -0.5, 0.25,
        0.5, 0.75,
    ];
    assert_eq!(
        blend::transform_rgba(&matrix, &[1.0, 0.5, 0.25, 0.0]),
        [-0.5, 0.5, 1.5, 1.0]
    );
    assert_eq!(
        blend::transform_rgba(&matrix, &[0.0, -1.0, 0.0, 1.0]),
        [0.5, 0.25, 0.5, 0.0]
    );

    let mut black = [0; 4];
    blend::add_extended(&mut black, &[2.0, -1.0, 0.0, 0.0], 15);
    assert_eq!(value(black[0]), 1.1591796875);
    assert_eq!(value(black[1]), -1.0);
}

#[test]
fn image_functions_by_number_and_name() {
    // CA::OGL::MetalContext::ImageFunction_codes in macOS 27.2.1.
    let codes = [
        b"src", b"xrg", b"sar", b"sxr", b"bra", b"brx", b"ara", b"arx", b"blk", b"sqr", b"cir",
        b"sup", b"si0", b"si1", b"rrg", b"uec", b"ues", b"crf", b"scf", b"ref", b"rsd", b"scd",
        b"usd", b"clr", b"red", b"alp", b"ybr", b"w30", b"fil", b"fls", b"stk", b"sts", b"inv",
        b"sa1", b"sr1", b"srg", b"ryb", b"wht", b"grn", b"blu", b"r3p", b"y3p", b"dst", b"ayc",
        b"byr", b"ycp", b"dfr", b"dfa",
    ];
    let mut known = 0;
    for (i, name) in codes.into_iter().enumerate() {
        let input = fragment::image_function(i as u32);
        assert_eq!(input, fragment::image_name(name));
        known += usize::from(input.is_some());
    }
    assert_eq!(known, 25);
    assert_eq!(fragment::image_function(codes.len() as u32), None);
    assert_eq!(fragment::image_name(b"id"), None);
    assert_eq!(fragment::image_name(b"sarM1"), Some(3));
    assert_eq!(fragment::image_name(b"srcCcl"), Some(1));

    let has_arg = |input| Fields::select(Fragment::Quartz as i32, 0, [input, 0], 0, 0, 0).arguments;
    // The different channel order or alpha means none is a plain texture.
    for name in [
        b"xrg", b"sar", b"sxr", b"ara", b"arx", b"inv", b"sa1", b"sr1", b"srg",
    ] {
        let input = i32::from(fragment::image_name(name).unwrap());
        assert_ne!(input, 0);
        assert_ne!(input, 1);
        assert!(textured(input));
        assert!(!has_arg(input));
    }
    assert!(textured(15) && has_arg(15) && has_arg(22));
    assert!(!textured(0));
    assert!(!textured(i32::from(fragment::image_function(8).unwrap())));
    assert!(!textured(25));
}

#[test]
fn air_routing_uses_only_active_image_records() {
    // SAFETY: A null configuration has no bytes. Every other call below
    // lends a fully initialized slice through the routing decision.
    assert!(!unsafe { requires_air(core::ptr::null(), 0) });
    // SAFETY: The count and both active record bytes fit each complete slice.
    let route = |bytes: &[u8]| unsafe { requires_air(bytes.as_ptr(), bytes.len()) };
    let mut config = [0; 40];
    for shape in [11, 18, 21] {
        config[0] = shape;
        config[16] = shape;
        config[36] = 0;
        assert!(!route(&config));
        config[36] = 1;
        assert!(!route(&config[..36]));
        assert!(route(&config));
        config[0] = 0;
        assert!(!route(&config));
        config[36] = 2;
        assert!(route(&config));
        config[16] = 20;
        assert!(!route(&config));
    }
}
