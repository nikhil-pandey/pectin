//! Independent render references and traces from the original mfcs.c fixtures.
mod colors;
mod coverage;
mod vertex;

#[test]
fn render() {
    crate::schedule::parity::lifetime();
    crate::specialization::parity::loads();
    super::templates::parity::templates();
    crate::compiler_ffi::parity::constants();
    crate::schedule::parity::scheduling();
    crate::render_ffi::parity::keys();
    crate::specialization::parity::specialization();
    coverage::window_server();
    vertex::vertex();
    vertex::inputs();
    colors::pipeline();
    colors::blend();
    primitives();
    super::raster::parity::states();
    super::raster::parity::stencil();
    stencil_draws();
    super::draw::parity::batch();
}

// Primitive selection from mfcs.c at 6867c23. The numbers come from
// mf_prim_type and MF_GS_PRIM_* in mfv3d.h.
fn primitives() {
    use super::{Primitive, ShaderIo};
    for flags in 0..32 {
        let io = ShaderIo {
            writes_layer: flags & 1 != 0,
            writes_point_size: flags & 2 != 0,
            reads_point_coord: flags & 4 != 0,
        };
        let vertex_only = flags & 8 != 0;
        let flip = flags & 16 != 0;
        let point_io = io.writes_point_size || io.reads_point_coord;
        for metal in 0..=255 {
            let predicted = io.predict(metal);
            assert_eq!(predicted.points, u8::from(metal == 1 && point_io));
            let layer = match metal {
                1 => 1,
                2 => 2,
                _ => 3,
            };
            assert_eq!(
                predicted.layer_prim,
                if io.writes_layer { layer } else { 0 }
            );
            for fill in 0..3 {
                for restart in 0..4 {
                    let actual = io.primitive(metal, vertex_only, fill, flip, restart);
                    let kind = match if vertex_only { 0 } else { metal } {
                        0 => 5,
                        1 => 3,
                        2 => 4,
                        3 => 0,
                        4 => 1,
                        _ => 255,
                    };
                    assert_eq!(actual.kind, kind);
                    if kind == 255 {
                        continue;
                    }
                    let layer = match kind {
                        5 => 1,
                        3 | 4 => 2,
                        1 => 4,
                        _ => 3,
                    };
                    let expected = Primitive {
                        kind,
                        layer_prim: if io.writes_layer { layer } else { 0 },
                        points: if (kind == 5 || fill == 2) && point_io {
                            1 + u8::from(flip && io.reads_point_coord)
                        } else {
                            0
                        },
                        restart: if restart != 0 {
                            restart == 2
                        } else {
                            metal == 2 || metal == 4
                        },
                    };
                    assert_eq!(actual, expected);
                }
            }
        }
    }
}

fn stencil_draws() {
    use super::{StencilDraws, StencilStep, stencil_draws};
    for front in 0..=255_u8 {
        for back in 0..=255_u8 {
            for depth in [false, true] {
                let mut expected = StencilDraws {
                    count: 0,
                    steps: [StencilStep::default(); 9],
                };
                for n in 0..=8 {
                    let mask = if n == 0 { 255 } else { 1 << (n - 1) };
                    if n != 0 && (front | back) & mask == 0 {
                        continue;
                    }
                    expected.steps[usize::from(expected.count)] = StencilStep {
                        number: n,
                        reference: if n != 0 { 255 } else { 0 },
                        depth_write: u8::from(n == 0 && depth),
                        front: front & mask,
                        back: back & mask,
                    };
                    expected.count += 1;
                }
                assert_eq!(stencil_draws(front, back, depth), expected);
            }
        }
    }
}
