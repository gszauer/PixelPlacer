use crate::adjust::Adjustment;
use photocraft_color::BlendMode;
use photocraft_doc::effects::Effect;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

pub type Point = [f32; 2];
pub type Rgba = [u8; 4];
pub const TILE: i32 = 64;
pub const TILE_BYTES: usize = 64 * 64 * 4;
pub const BLENDS: [BlendMode; 12] = [
    BlendMode::Normal,
    BlendMode::Multiply,
    BlendMode::Screen,
    BlendMode::Overlay,
    BlendMode::Darken,
    BlendMode::Lighten,
    BlendMode::ColorDodge,
    BlendMode::ColorBurn,
    BlendMode::HardLight,
    BlendMode::SoftLight,
    BlendMode::Difference,
    BlendMode::Exclusion,
];

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Bytes(#[serde(with = "encoded")] pub Vec<u8>);
mod encoded {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    pub fn serialize<S: Serializer>(b: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&STANDARD.encode(b))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        STANDARD
            .decode(String::deserialize(d)?)
            .map_err(Error::custom)
    }
}

// Tile representation used by the earlier project formats.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Pixels {
    pub tiles: BTreeMap<i64, Arc<Bytes>>,
}
impl Pixels {
    pub fn key(x: i32, y: i32) -> i64 {
        (i64::from(x) << 32) | i64::from(y as u32)
    }
    pub fn coords(key: i64) -> (i32, i32) {
        ((key >> 32) as i32, key as i32)
    }
    fn address(x: i32, y: i32) -> (i64, usize) {
        (
            Self::key(x.div_euclid(TILE), y.div_euclid(TILE)),
            ((y.rem_euclid(TILE) * TILE + x.rem_euclid(TILE)) * 4) as usize,
        )
    }
    pub fn get(&self, x: i32, y: i32) -> Rgba {
        let (key, i) = Self::address(x, y);
        self.tiles
            .get(&key)
            .map_or([0; 4], |t| t.0[i..i + 4].try_into().unwrap())
    }
    pub fn set(&mut self, x: i32, y: i32, c: Rgba) {
        let (key, i) = Self::address(x, y);
        if c == [0; 4] && !self.tiles.contains_key(&key) {
            return;
        }
        let tile = self
            .tiles
            .entry(key)
            .or_insert_with(|| Arc::new(Bytes(vec![0; TILE_BYTES])));
        Arc::make_mut(tile).0[i..i + 4].copy_from_slice(&c);
    }
    pub fn from_image(w: u32, rgba: &[u8]) -> Self {
        let mut p = Self::default();
        for (i, c) in rgba.chunks_exact(4).enumerate() {
            if c[3] > 0 {
                p.set(
                    (i % w as usize) as i32,
                    (i / w as usize) as i32,
                    c.try_into().unwrap(),
                );
            }
        }
        p
    }
    pub fn sample(&self, p: Point, smooth: bool) -> Rgba {
        if !smooth {
            return self.get(p[0].floor() as i32, p[1].floor() as i32);
        }
        let (x, y) = (p[0] - 0.5, p[1] - 0.5);
        let (ix, iy) = (x.floor() as i32, y.floor() as i32);
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let mut sum = [0.; 4];
        for (dx, dy, w) in [
            (0, 0, (1. - fx) * (1. - fy)),
            (1, 0, fx * (1. - fy)),
            (0, 1, (1. - fx) * fy),
            (1, 1, fx * fy),
        ] {
            let c = self.get(ix.saturating_add(dx), iy.saturating_add(dy));
            let a = c[3] as f32 * w;
            for k in 0..3 {
                sum[k] += c[k] as f32 * a;
            }
            sum[3] += a;
        }
        if sum[3] <= 0. {
            return [0; 4];
        }
        [
            (sum[0] / sum[3]).round() as u8,
            (sum[1] / sum[3]).round() as u8,
            (sum[2] / sum[3]).round() as u8,
            sum[3].round() as u8,
        ]
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Matrix(pub [f32; 6]);
impl Default for Matrix {
    fn default() -> Self {
        Self([1., 0., 0., 1., 0., 0.])
    }
}
impl Matrix {
    pub fn translate(x: f32, y: f32) -> Self {
        Self([1., 0., 0., 1., x, y])
    }
    pub fn scale(x: f32, y: f32) -> Self {
        Self([x, 0., 0., y, 0., 0.])
    }
    pub fn rotate(r: f32) -> Self {
        let (s, c) = r.sin_cos();
        Self([c, s, -s, c, 0., 0.])
    }
    pub fn point(self, [x, y]: Point) -> Point {
        let [a, b, c, d, e, f] = self.0;
        [a * x + c * y + e, b * x + d * y + f]
    }
    // Apply self first, next second.
    pub fn then(self, next: Self) -> Self {
        let [a, b, c, d, e, f] = self.0;
        let [g, h, i, j, k, l] = next.0;
        Self([
            g * a + i * b,
            h * a + j * b,
            g * c + i * d,
            h * c + j * d,
            g * e + i * f + k,
            h * e + j * f + l,
        ])
    }
    pub fn around(self, p: Point) -> Self {
        Self::translate(-p[0], -p[1])
            .then(self)
            .then(Self::translate(p[0], p[1]))
    }
    pub fn inverse(self) -> Option<Self> {
        let [a, b, c, d, e, f] = self.0;
        let det = a * d - b * c;
        if det.abs() < 1e-8 {
            return None;
        }
        Some(Self([
            d / det,
            -b / det,
            -c / det,
            a / det,
            (c * f - d * e) / det,
            (b * e - a * f) / det,
        ]))
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Caption {
    pub value: String,
    pub family: String,
    pub size: f32,
    pub color: Rgba,
    pub bold: bool,
    pub italic: bool,
    pub align: u8,
}
impl Default for Caption {
    fn default() -> Self {
        Self {
            value: "Text".into(),
            family: "Inter".into(),
            size: 32.,
            color: [30, 32, 35, 255],
            bold: false,
            italic: false,
            align: 0,
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub enum Content {
    Pixels(Pixels),
    Text(Caption),
    Adjustment(Adjustment),
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Layer {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_color: Option<String>,
    pub visible: bool,
    pub locked: bool,
    pub opacity: f32,
    pub blend: BlendMode,
    pub transform: Matrix,
    pub smooth: bool,
    pub pivot: Point,
    // None identifies older projects, which stored only the pivot coordinates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_pivot: Option<bool>,
    pub effects: Vec<Effect>,
    pub content: Content,
}
impl Layer {
    pub fn new(name: impl Into<String>, content: Content) -> Self {
        Self {
            name: name.into(),
            label_color: None,
            visible: true,
            locked: false,
            opacity: 1.,
            blend: BlendMode::Normal,
            transform: Matrix::default(),
            smooth: false,
            pivot: [0., 0.],
            custom_pivot: Some(false),
            effects: vec![],
            content,
        }
    }
    pub fn pixels(name: impl Into<String>) -> Self {
        Self::new(name, Content::Pixels(Pixels::default()))
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Project {
    #[serde(default = "default_resolution")]
    pub pixels_per_inch: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exif: Option<Arc<Bytes>>,
    pub name: String,
    pub w: u32,
    pub h: u32,
    pub layers: Vec<Layer>,
    pub fonts: BTreeMap<String, Arc<Bytes>>,
}
fn default_resolution() -> f64 {
    72.
}
impl Project {
    pub fn new(name: impl Into<String>, w: u32, h: u32) -> Self {
        let mut layer = Layer::pixels("Layer 1");
        layer.pivot = [w as f32 / 2., h as f32 / 2.];
        Self {
            name: name.into(),
            w,
            h,
            pixels_per_inch: default_resolution(),
            exif: None,
            layers: vec![layer],
            fonts: BTreeMap::new(),
        }
    }
}
pub fn dimensions(w: u32, h: u32) -> Result<(), String> {
    if w == 0 || h == 0 || w > 16384 || h > 16384 || u64::from(w) * u64::from(h) > 32 * 1024 * 1024
    {
        Err("Canvas dimensions exceed the available editing budget (32 megapixels, 16384 pixels per edge).".into())
    } else {
        Ok(())
    }
}
