// Port of tests/graphics/test_raster.c at 8b9bac3b.
use super::{Canvas, Lighting, Vertex};

#[test]
fn triangles() {
    let mut light = Lighting {
        mvp: [
            1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
        ],
        direction: [0., 0., 1., 1.],
    };
    let mut vertices = [[-1., 1., 0.], [-1., -1., 0.], [1., 1., 0.]].map(|position| Vertex {
        position,
        normal: [0.; 3],
        rgba: [1., 0., 0., 0.],
    });
    vertices[0].rgba[3] = 0.5;
    let mut color = [0; 8 * 11];
    let mut depth = [1.; 64];
    let canvas = Canvas {
        width: 8,
        height: 8,
        pitch: 11,
    };
    let draw = |vertices, light: &Lighting, cull, depth: &mut [f32], color: &mut [u32]| {
        canvas.triangle(vertices, light, cull, depth, |i, value| color[i] = value);
    };
    draw(vertices, &light, true, &mut depth, &mut color);
    for y in 0..8 {
        for x in 0..11 {
            let covered = x + y < 8;
            assert_eq!(color[11 * y + x], if covered { 0x7fff_0000 } else { 0 });
            if x < 8 {
                assert_eq!(depth[8 * y + x], if covered { 0. } else { 1. });
            }
        }
    }

    vertices[1].rgba = [0., 1., 0., 0.];
    vertices[2].rgba = [0., 0., 1., 0.];
    draw(vertices, &light, false, &mut depth, &mut color);
    assert_eq!(color[0], 0x7fff_0000); // strict depth
    for vertex in &mut vertices {
        vertex.position[2] = -0.5;
    }
    draw(vertices, &light, true, &mut depth, &mut color);
    assert_eq!(color[0], 0xffdf_0f0f);
    assert_eq!(depth[0], -0.5);
    assert_eq!(color[7 * 11], 0xff00_ef0f);
    let reversed = [vertices[2], vertices[1], vertices[0]];
    depth[0] = 1.;
    draw(reversed, &light, true, &mut depth, &mut color);
    assert_eq!(depth[0], 1.);
    light.mvp[15] = 0.079;
    draw(reversed, &light, false, &mut depth, &mut color);
    assert_eq!(depth[0], 1.);
    light.mvp[15] = 1.;
    draw(reversed, &light, false, &mut depth, &mut color);
    assert_eq!(depth[0], -0.5);
    vertices[0].normal[2] = 1.;
    let point = vertices[0].project(&light, 8, 8).unwrap();
    assert_eq!(point.bgr[2], 1.);
    assert!(point.bgr[0] > 0.19 && point.bgr[0] < 0.20);
}
