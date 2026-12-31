//! Weather marks. All parts share a 32-unit square, including the precipitation.
use smooth_compose::Painter;
use smooth_core::color::rgb;
use smooth_core::feeds::Sky;
use smooth_core::{rect, Rect};

pub fn sky_icon(p: &Painter, sky: Sky, day: bool, area: Rect, dark: bool) {
    let size = area.w.min(area.h);
    let k = size / 32.0;
    let a = area.center(size, size);
    let at = |x: f32, y: f32| (a.x + x * k, a.y + y * k);
    let bounds = |x, y, w: f32, h: f32| {
        let (x, y) = at(x, y);
        rect(x, y, w * k, h * k)
    };
    let line = |from, to, w: f32, color| p.polyline(&[from, to], color, Some(w * k));
    let large = size >= 24.0;
    let gold = rgb(if dark { 0xffce52 } else { 0xe39208 });
    if matches!(sky, Sky::Clear | Sky::Partly) {
        let partly = sky == Sky::Partly;
        if day {
            let (x, y, radius) = if partly { (11.5, 11.5, if large { 6.4 } else { 8.5 }) } else { (16., 16., 8.3) };
            let disk = bounds(x - radius, y - radius, radius * 2., radius * 2.);
            p.exactly(|p| p.fill_gradient(disk, disk.w / 2., &[(0., rgb(0xffe57a)), (1., rgb(if dark { 0xffae24 } else { 0xf18a06 }))], false));
            if !partly || large {
                for i in 0..8 {
                    if partly && (0..=2).contains(&i) { continue; }
                    let (dy, dx) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                    let ray = |d: f32| at(x + dx * d, y + dy * d);
                    let (inner, outer) = if partly { (8.6, 10.1) } else { (11.8, 14.1) };
                    line(ray(inner), ray(outer), if large { 2.0 } else { 2.8 }, gold);
                }
            }
        } else {
            // The concave edge leaves the real backdrop visible.
            let moon = if partly { bounds(2., 2., 19., 19.) } else { bounds(2., 2., 28., 28.) };
            p.fill_curves(moon, (0.46, 0.), &[
                [0.20, 0.02, 0., 0.24, 0., 0.50],
                [0., 0.78, 0.22, 1., 0.50, 1.],
                [0.76, 1., 0.96, 0.82, 1., 0.58],
                [0.58, 0.70, 0.30, 0.36, 0.46, 0.],
            ], rgb(if dark { 0xfff6bf } else { 0xffdf83 }), rgb(if dark { 0xffd675 } else { 0xd89526 }));
            if large && !partly {
                p.polyline(&[(24., 3.), (25.1, 6.9), (29., 8.), (25.1, 9.1), (24., 13.), (22.9, 9.1), (19., 8.), (22.9, 6.9)].map(|(x, y)| at(x, y)), gold, None);
            }
        }
        if !partly { return; }
    }

    // A single outline keeps the lobes seamless, even through translucent glass.
    let cloud = match sky {
        Sky::Partly => bounds(4., 10., 27., 19.),
        Sky::Cloudy => bounds(1., 5., 30., 22.),
        _ => bounds(1., 1.5, 30., 17.5),
    };
    let (top, base) = if dark { (0xf9fcff, 0xb6cce3) } else { (0x8da7c3, 0x506a8c) };
    p.fill_curves(cloud, (0.22, 1.), &[
        [0.10, 1., 0., 0.87, 0., 0.68],
        [0., 0.51, 0.09, 0.38, 0.20, 0.36],
        [0.24, 0.14, 0.35, 0., 0.50, 0.],
        [0.65, 0., 0.76, 0.13, 0.80, 0.33],
        [0.92, 0.36, 1., 0.49, 1., 0.66],
        [1., 0.85, 0.90, 1., 0.77, 1.],
    ], rgb(top), rgb(base));
    match sky {
        Sky::Fog => {
            line(at(4., 23.), at(28., 23.), 3., rgb(base));
            line(at(8., 29.), at(24., 29.), 3., rgb(base));
        }
        Sky::Rain => {
            let blue = rgb(if dark { 0x68c5ff } else { 0x1476cd });
            for (x, y) in [(9., 23.), (17.5, 25.), (26., 23.)] {
                line(at(x, y), at(x - 2.3, y + 4.7), if large { 2.7 } else { 3.6 }, blue);
            }
        }
        Sky::Snow => {
            let ice = rgb(if dark { 0xdaf6ff } else { 0x3875a7 });
            for (x, y) in [(7., 24.5), (16., 27.5), (25., 24.5)] {
                if large {
                    for (dx, dy) in [(0., 3.2), (2.8, 1.6), (2.8, -1.6)] {
                        line(at(x - dx, y - dy), at(x + dx, y + dy), 1.35, ice);
                    }
                } else {
                    let (x, y) = at(x, y);
                    p.circle(x, y, 2.65 * k, ice);
                }
            }
        }
        Sky::Storm => {
            let bolt = [(15., 14.5), (23., 14.5), (18., 21.), (23., 21.), (11.5, 31.5), (14.5, 24.), (9., 24.)];
            p.polyline(&bolt.map(|(x, y)| at(x, y)), gold, None);
        }
        _ => {}
    }
}
