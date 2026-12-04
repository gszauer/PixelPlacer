use crate::model::*;
use photocraft_color::{Color, ColorMode, PixelFormat, SampleType};
use photocraft_doc::{
    Document, Pattern, TextLayer,
    text::{ParagraphRun, ParagraphStyle, TextAlign},
};
use photocraft_geom::{Rect, Size};
use photocraft_raster::Surface;
use photocraft_text::TextEngine;
use std::{cell::RefCell, collections::BTreeMap, sync::Arc};

pub fn color(c: Rgba) -> Color {
    Color::rgba(
        c[0] as f32 / 255.,
        c[1] as f32 / 255.,
        c[2] as f32 / 255.,
        c[3] as f32 / 255.,
    )
}
struct Fonts {
    engine: TextEngine,
    embedded: BTreeMap<String, Arc<Bytes>>,
}
thread_local! {static FONTS:RefCell<Fonts>=RefCell::new(Fonts{engine:TextEngine::new(),embedded:BTreeMap::new()});}
pub fn render_caption(
    t: &Caption,
    fonts: &BTreeMap<String, Arc<Bytes>>,
) -> (
    photocraft_text::layout::TextLayout,
    photocraft_text::render::Rendered,
) {
    FONTS.with(|f| {
        let mut f = f.borrow_mut();
        if f.embedded.len() != fonts.len()
            || fonts
                .iter()
                .any(|(name, bytes)| !f.embedded.get(name).is_some_and(|b| Arc::ptr_eq(b, bytes)))
        {
            f.engine = TextEngine::new();
            for (name, b) in fonts {
                f.engine.register_font_data_as(b.0.clone(), name);
            }
            f.embedded = fonts.clone();
        }
        let text = native_caption(t);
        f.engine.render(&text, 72., PixelFormat::RGBA8)
    })
}
pub(crate) fn native_caption(t: &Caption) -> TextLayer {
    let family = if t.family.is_empty() || t.family == "Internal Font" {
        "Inter"
    } else {
        &t.family
    };
    let mut text = TextLayer {
        text: t.value.clone(),
        font_family: family.into(),
        size_pt: t.size,
        color: color(t.color),
        ..Default::default()
    };
    text.runs = text.char_runs();
    for r in &mut text.runs {
        r.style.weight = if t.bold { 700 } else { 400 };
        r.style.italic = t.italic;
    }
    text.paragraphs = vec![ParagraphRun {
        len: t.value.len(),
        style: ParagraphStyle {
            align: match t.align {
                1 => TextAlign::Center,
                2 => TextAlign::Right,
                _ => TextAlign::Left,
            },
            ..Default::default()
        },
    }];
    text
}
fn text_surface(t: &Caption, fonts: &BTreeMap<String, Arc<Bytes>>) -> (Surface, Rect) {
    let (_, rendered) = render_caption(t, fonts);
    (rendered.surface, rendered.rect)
}

pub fn text_size(t: &Caption, fonts: &BTreeMap<String, Arc<Bytes>>) -> (f32, f32) {
    let (_, r) = text_surface(t, fonts);
    (r.width() as f32, r.height() as f32)
}
pub fn raw_pixels(l: &Layer, fonts: &BTreeMap<String, Arc<Bytes>>) -> Pixels {
    match &l.content {
        Content::Pixels(p) => p.clone(),
        Content::Text(t) => {
            let (s, r) = text_surface(t, fonts);
            if r.width() == 0 {
                return Pixels::default();
            }
            Pixels::from_image(r.width(), &s.to_interleaved(r))
        }
        Content::Adjustment(_) => Pixels::default(),
    }
}
pub(crate) fn pixel_surface(pixels: &Pixels, tx: i32, ty: i32) -> Surface {
    let mut s = Surface::new(PixelFormat::RGBA8);
    for (&key, tile) in &pixels.tiles {
        let (x, y) = Pixels::coords(key);
        s.write_interleaved(
            Rect::from_xywh(x * TILE + tx, y * TILE + ty, TILE as u32, TILE as u32),
            &tile.0,
        );
    }
    s
}
pub fn layer_surface(l: &Layer, p: &Project) -> Result<Surface, String> {
    let pixels = raw_pixels(l, &p.fonts);
    let [a, b, c, d, tx, ty] = l.transform.0;
    if [a, b, c, d] == [1., 0., 0., 1.] && tx.fract() == 0. && ty.fract() == 0. {
        return Ok(pixel_surface(&pixels, tx as i32, ty as i32));
    }
    let mut surface = Surface::new(PixelFormat::RGBA8);
    let Some(inverse) = l.transform.inverse() else {
        return Ok(surface);
    };
    // A transformed legacy layer can extend outside its canvas. Only visit destination tiles
    // reached by source ink, so distant marks retain their positions without allocating the gap.
    let mut tiles = std::collections::BTreeSet::new();
    let padding = if l.smooth { 1. } else { 0. };
    const MAX_TILES: usize = 32 * 1024 * 1024 / (TILE * TILE) as usize;
    for (&key, bytes) in &pixels.tiles {
        let (tile_x, tile_y) = Pixels::coords(key);
        let (mut left, mut top, mut right, mut bottom) = (TILE, TILE, 0, 0);
        for (i, rgba) in bytes.0.chunks_exact(4).enumerate() {
            if rgba[3] != 0 {
                let (x, y) = (i as i32 % TILE, i as i32 / TILE);
                left = left.min(x);
                top = top.min(y);
                right = right.max(x + 1);
                bottom = bottom.max(y + 1);
            }
        }
        if left >= right {
            continue;
        }
        let xs = [
            (tile_x * TILE + left) as f32 - padding,
            (tile_x * TILE + right) as f32 + padding,
        ];
        let ys = [
            (tile_y * TILE + top) as f32 - padding,
            (tile_y * TILE + bottom) as f32 + padding,
        ];
        let corners = [
            l.transform.point([xs[0], ys[0]]),
            l.transform.point([xs[1], ys[0]]),
            l.transform.point([xs[1], ys[1]]),
            l.transform.point([xs[0], ys[1]]),
        ];
        let tile_bounds = |axis: usize| -> Result<(i32, i32), String> {
            let min = corners
                .iter()
                .map(|pt| pt[axis])
                .fold(f32::INFINITY, f32::min)
                .floor() as f64;
            let end = corners
                .iter()
                .map(|pt| pt[axis])
                .fold(f32::NEG_INFINITY, f32::max)
                .ceil() as f64;
            if min < f64::from(i32::MIN + TILE) || end > f64::from(i32::MAX - TILE) {
                return Err(format!(
                    "Layer '{}' extends beyond the supported coordinate range.",
                    l.name
                ));
            }
            Ok((
                (min as i32).div_euclid(TILE),
                (end as i32 - 1).div_euclid(TILE),
            ))
        };
        let (x0, x1) = tile_bounds(0)?;
        let (y0, y1) = tile_bounds(1)?;
        for y in y0..=y1 {
            for x in x0..=x1 {
                tiles.insert((x, y));
                if tiles.len() > MAX_TILES {
                    return Err(format!(
                        "Layer '{}' exceeds the 32 megapixel legacy transform budget.",
                        l.name
                    ));
                }
            }
        }
    }
    for (tx, ty) in tiles {
        for y in ty * TILE..(ty + 1) * TILE {
            for x in tx * TILE..(tx + 1) * TILE {
                let ink = pixels.sample(inverse.point([x as f32 + 0.5, y as f32 + 0.5]), l.smooth);
                if ink[3] > 0 {
                    surface.write_pixel(x, y, &ink.map(|v| f32::from(v) / 255.));
                }
            }
        }
    }
    Ok(surface)
}
pub(crate) fn scene(p: &Project) -> Document {
    let mut scene = Document::new(
        "PixelPlacer",
        Size {
            width: p.w,
            height: p.h,
        },
        ColorMode::Rgb,
        SampleType::U8,
    );
    for (id, name) in [
        ("checker", "Checker"),
        ("stripes", "Stripes"),
        ("dots", "Dots"),
    ] {
        let mut data = vec![0; 8 * 8 * 4];
        for y in 0..8 {
            for x in 0..8 {
                let lit = match id {
                    "checker" => ((x / 4 + y / 4) % 2) == 0,
                    "stripes" => (x + y) % 8 < 3,
                    _ => (x as i32 - 4).pow(2) + (y as i32 - 4).pow(2) < 5,
                };
                let c = if lit { 235 } else { 65 };
                data[(y * 8 + x) * 4..(y * 8 + x) * 4 + 4].copy_from_slice(&[c, c, c, 255]);
            }
        }
        let mut pat = Pattern::new(
            name,
            Surface::from_interleaved(PixelFormat::RGBA8, Rect::from_xywh(0, 0, 8, 8), &data),
            8,
            8,
        );
        pat.id = id.into();
        scene.patterns.push(pat);
    }
    scene
}
