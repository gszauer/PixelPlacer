use crate::model::Rgba;
use serde::{Deserialize, Serialize};
pub const NAMES: [&str; 10] = [
    "Brightness & Contrast",
    "Temperature & Tint",
    "Hue & Saturation",
    "Vibrance",
    "Color Balance",
    "Highlights & Shadows",
    "Exposure",
    "Levels",
    "Invert",
    "Black & White",
];
pub type Control = (&'static str, f32, f32, f32);
pub fn controls(kind: usize) -> &'static [Control] {
    match kind {
        0 => &[
            ("Brightness", -100., 100., 0.),
            ("Contrast", -100., 100., 0.),
        ],
        1 => &[("Temperature", -100., 100., 0.), ("Tint", -100., 100., 0.)],
        2 => &[
            ("Hue", -180., 180., 0.),
            ("Saturation", -100., 100., 0.),
            ("Lightness", -100., 100., 0.),
        ],
        3 => &[("Vibrance", -100., 100., 0.)],
        4 => &[
            ("Shadow R", -100., 100., 0.),
            ("Shadow G", -100., 100., 0.),
            ("Shadow B", -100., 100., 0.),
            ("Midtone R", -100., 100., 0.),
            ("Midtone G", -100., 100., 0.),
            ("Midtone B", -100., 100., 0.),
            ("Highlight R", -100., 100., 0.),
            ("Highlight G", -100., 100., 0.),
            ("Highlight B", -100., 100., 0.),
        ],
        5 => &[
            ("Highlights", -100., 100., 0.),
            ("Shadows", -100., 100., 0.),
        ],
        6 => &[
            ("Exposure", -5., 5., 0.),
            ("Offset", -0.5, 0.5, 0.),
            ("Gamma", 0.01, 9.99, 1.),
        ],
        7 => &[
            ("Input black", 0., 255., 0.),
            ("Input gamma", 0.01, 9.99, 1.),
            ("Input white", 0., 255., 255.),
            ("Output black", 0., 255., 0.),
            ("Output white", 0., 255., 255.),
        ],
        9 => &[
            ("Reds", -200., 300., 40.),
            ("Yellows", -200., 300., 60.),
            ("Greens", -200., 300., 40.),
            ("Cyans", -200., 300., 60.),
            ("Blues", -200., 300., 20.),
            ("Magentas", -200., 300., 80.),
            ("Tint hue", 0., 360., 0.),
            ("Tint amount", 0., 100., 0.),
        ],
        _ => &[],
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Adjustment {
    pub kind: usize,
    pub values: Vec<f32>,
    #[serde(default)]
    pub legacy_bw: bool,
}
impl Adjustment {
    pub fn new(kind: usize) -> Self {
        Self {
            kind,
            legacy_bw: false,
            values: controls(kind).iter().map(|c| c.3).collect(),
        }
    }
    pub fn apply(&self, c: Rgba) -> Rgba {
        if c[3] == 0 {
            return c;
        }
        let mut v = [c[0], c[1], c[2]].map(|x| x as f32 / 255.);
        let p = &self.values;
        let [r, g, b] = v;
        let lum = 0.299 * r + 0.587 * g + 0.114 * b;
        let shadows = (1. - 2. * lum).clamp(0., 1.);
        let highlights = (2. * lum - 1.).clamp(0., 1.);
        match self.kind {
            0 => v = v.map(|x| (x - 0.5) * (1. + p[1] / 100.) + 0.5 + p[0] / 100.),
            1 => {
                v[0] += 0.003 * p[0] + 0.0015 * p[1];
                v[1] -= 0.003 * p[1];
                v[2] += -0.003 * p[0] + 0.0015 * p[1];
            }
            2 => {
                let hi = r.max(g).max(b);
                let lo = r.min(g).min(b);
                let delta = hi - lo;
                if delta > 0. {
                    let l = (hi + lo) * 0.5;
                    let s = (delta / (1. - (2. * l - 1.).abs()).max(1e-8) * (1. + p[1] / 100.))
                        .clamp(0., 1.);
                    let hue = if hi == r {
                        (g - b) / delta
                    } else if hi == g {
                        (b - r) / delta + 2.
                    } else {
                        (r - g) / delta + 4.
                    };
                    let h = (hue / 6. + p[0] / 360.).rem_euclid(1.);
                    let light = (l + p[2] / 100.).clamp(0., 1.);
                    let a = s * light.min(1. - light);
                    v = [0., 8., 4.].map(|n| {
                        let k = (n + h * 12.) % 12.;
                        light - a * (k - 3.).min(9. - k).clamp(-1., 1.)
                    });
                }
            }
            3 => {
                let hi = r.max(g).max(b);
                let lo = r.min(g).min(b);
                let avg = (r + g + b) / 3.;
                let boost = if hi > 0. { lo / hi * p[0] / 100. } else { 0. };
                v = v.map(|x| x + (x - avg) * boost);
            }
            4 => {
                for k in 0..3 {
                    v[k] += (shadows * p[k]
                        + (1. - shadows - highlights) * p[k + 3]
                        + highlights * p[k + 6])
                        / 200.;
                }
            }
            5 => v = v.map(|x| x + (shadows * p[1] - highlights * p[0]) / 100.),
            6 => {
                v = v.map(|x| {
                    (x * 2f32.powf(p[0]) + p[1])
                        .max(0.)
                        .powf(1. / p[2].max(0.01))
                })
            }
            7 => {
                v = v.map(|x| {
                    (((x * 255. - p[0]) / (p[2] - p[0]).max(0.01))
                        .clamp(0., 1.)
                        .powf(1. / p[1].max(0.01))
                        * (p[4] - p[3])
                        + p[3])
                        / 255.
                })
            }
            8 => v = v.map(|x| 1. - x),
            9 if self.legacy_bw => {
                let gray = ((r * p[0] + g * p[2] + b * p[4]) / 100.).clamp(0., 1.);
                v = [1., 0.9, 0.7].map(|t| gray * (1. + (t - 1.) * p[7] / 100.));
            }
            9 => {
                let hi = r.max(g).max(b);
                let lo = r.min(g).min(b);
                let chroma = hi - lo;
                let sector = if chroma == 0. {
                    0.
                } else if hi == r {
                    ((g - b) / chroma).rem_euclid(6.)
                } else if hi == g {
                    (b - r) / chroma + 2.
                } else {
                    (r - g) / chroma + 4.
                };
                let k = sector.floor() as usize % 6;
                let mix = p[k] + (p[(k + 1) % 6] - p[k]) * sector.fract();
                let gray = (lo + chroma * mix / 100.).clamp(0., 1.);
                let amount = p[7] / 100. * gray.min(1. - gray);
                v = [0., 8., 4.].map(|off| {
                    let k = (off + p[6] / 30.).rem_euclid(12.);
                    gray - amount * (k - 3.).min(9. - k).clamp(-1., 1.)
                });
            }
            _ => {}
        }
        [
            (v[0] * 255.).round() as u8,
            (v[1] * 255.).round() as u8,
            (v[2] * 255.).round() as u8,
            c[3],
        ]
    }
}
