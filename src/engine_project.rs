//! Read and write layered PixelPlacer projects and convert older project revisions on import.
use crate::{
    adjust,
    model::{Content, Project},
    project, render,
};
use photocraft_doc::{Adjustment, Document, Layer, LayerContent};
use photocraft_engine::error::editor_diagnostic;
use photocraft_geom::Affine;
use std::sync::Arc;

const HEADER: &[u8] = b"1PPS\x04\0\0\0";
const FONT_PREFIX: &str = "PixelPlacer:Font:";

pub fn load(
    name: &str,
    data: &[u8],
    opts: &photocraft_io::ImportOptions,
) -> Result<(Document, Vec<String>), String> {
    if let Some(bytes) = data.strip_prefix(HEADER) {
        let doc = photocraft_format::load_from_bytes(bytes).map_err(|e| e.to_string())?;
        restore_fonts(&doc)?;
        return Ok((doc, Vec::new()));
    }
    if data.starts_with(b"1PPS") {
        let legacy = project::decode(data, name)?;
        return convert(&legacy);
    }
    photocraft_io::import_with_options(name, data, opts)
        .map(|r| {
            (
                r.document,
                r.warnings.into_iter().map(editor_diagnostic).collect(),
            )
        })
        .map_err(|e| editor_diagnostic(e.to_string()))
}

pub fn save(
    doc: &Document,
    path: &str,
    settings: &photocraft_ui_egui::ExportSettings,
) -> Result<(Vec<u8>, Vec<String>), String> {
    if photocraft_ui_egui::is_project_path(path) {
        let bytes = photocraft_format::save_to_bytes(doc, &Default::default())
            .map_err(|e| e.to_string())?;
        let mut output = Vec::with_capacity(HEADER.len() + bytes.len());
        output.extend_from_slice(HEADER);
        output.extend_from_slice(&bytes);
        return Ok((output, Vec::new()));
    }
    // Embedded project fonts belong to the editable file, not the image's exported text tags.
    let mut export;
    let doc = if doc
        .metadata
        .text
        .iter()
        .any(|(k, _)| k.starts_with(FONT_PREFIX))
    {
        export = doc.clone();
        export
            .metadata
            .text
            .retain(|(k, _)| !k.starts_with(FONT_PREFIX));
        &export
    } else {
        doc
    };
    photocraft_io::export(doc, path, &settings.io_options())
        .map(|r| {
            (
                r.bytes,
                r.warnings.into_iter().map(editor_diagnostic).collect(),
            )
        })
        .map_err(|e| editor_diagnostic(e.to_string()))
}

fn restore_fonts(doc: &Document) -> Result<(), String> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    for (key, encoded) in &doc.metadata.text {
        if let Some(family) = key.strip_prefix(FONT_PREFIX) {
            let data = STANDARD
                .decode(encoded)
                .map_err(|e| format!("Embedded font {family}: {e}"))?;
            photocraft_text::shared()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .register_font_data_as(data, family);
        }
    }
    Ok(())
}

fn convert(project: &Project) -> Result<(Document, Vec<String>), String> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let mut doc = render::scene(project);
    doc.name = project.name.clone();
    doc.resolution_dpi = project.pixels_per_inch as f32;
    doc.metadata.exif = project.exif.as_ref().map(|bytes| Arc::new(bytes.0.clone()));
    for (family, bytes) in &project.fonts {
        doc.metadata
            .text
            .push((format!("{FONT_PREFIX}{family}"), STANDARD.encode(&bytes.0)));
    }
    restore_fonts(&doc)?;
    let mut warnings = Vec::new();
    for old in &project.layers {
        let content = match &old.content {
            Content::Pixels(_) => LayerContent::Raster(render::layer_surface(old, project)?),
            Content::Text(caption) => {
                let mut text = render::native_caption(caption);
                // Old files measured type in pixels at 72 dpi and placed its tight bitmap's top left.
                let (_, rendered) = render::render_caption(caption, &project.fonts);
                let scale = 72. / doc.resolution_dpi;
                text.size_pt *= scale;
                for run in &mut text.runs {
                    run.style.size_pt *= scale;
                }
                let origin =
                    Affine::translate(-f64::from(rendered.rect.x0), -f64::from(rendered.rect.y0));
                text.transform = origin.then(&Affine {
                    m: old.transform.0.map(f64::from),
                });
                text.cache = Some(render::layer_surface(old, project)?);
                LayerContent::Text(text)
            }
            Content::Adjustment(a) => {
                if a.kind == 5 || (a.kind == 9 && (a.legacy_bw || a.values[7] != 0.)) {
                    warnings.push(format!("{} was converted to a Color Lookup adjustment to preserve its legacy color response.", old.name));
                }
                LayerContent::Adjustment(native_adjustment(a))
            }
        };
        let mut layer = Layer::new(&old.name, content);
        layer.visible = old.visible;
        layer.locks.all = old.locked;
        layer.opacity = old.opacity;
        layer.blend = old.blend;
        layer.label = old
            .label_color
            .as_deref()
            .and_then(|id| photocraft_doc::LabelColor::from_id(&id.to_ascii_lowercase()))
            .unwrap_or_default();
        layer.effects.enabled = true;
        layer.effects.items = old.effects.clone();
        doc.layers.push(layer);
    }
    Ok((doc, warnings))
}

fn native_adjustment(a: &adjust::Adjustment) -> Adjustment {
    use photocraft_doc::adjust::{HueRange, LevelsChannel};
    let p = &a.values;
    match a.kind {
        0 => Adjustment::BrightnessContrast {
            brightness: p[0],
            contrast: p[1],
            legacy: true,
        },
        1 => Adjustment::ChannelMixer {
            matrix: [
                [1., 0., 0., 0.003 * p[0] + 0.0015 * p[1]],
                [0., 1., 0., -0.003 * p[1]],
                [0., 0., 1., -0.003 * p[0] + 0.0015 * p[1]],
            ],
            monochrome: false,
            cmyk: None,
        },
        2 => Adjustment::HueSaturation {
            hue: p[0],
            saturation: p[1],
            lightness: p[2],
            colorize: false,
            ranges: HueRange::defaults(),
        },
        3 => Adjustment::Vibrance {
            vibrance: p[0],
            saturation: 0.,
        },
        4 => Adjustment::ColorBalance {
            shadows: [p[0], p[1], p[2]],
            midtones: [p[3], p[4], p[5]],
            highlights: [p[6], p[7], p[8]],
            preserve_luminosity: false,
        },
        6 => Adjustment::Exposure {
            exposure: p[0],
            offset: p[1],
            gamma: p[2],
        },
        7 => Adjustment::Levels {
            master: LevelsChannel {
                in_black: p[0] / 255.,
                gamma: p[1],
                in_white: p[2] / 255.,
                out_black: p[3] / 255.,
                out_white: p[4] / 255.,
            },
            per_channel: Default::default(),
            space: Default::default(),
            black: Default::default(),
        },
        8 => Adjustment::Invert,
        9 if !a.legacy_bw && p[7] == 0. => Adjustment::BlackWhite {
            weights: [p[0], p[1], p[2], p[3], p[4], p[5]],
            tint: None,
        },
        _ => {
            let size = 33u32;
            let mut lut = Vec::with_capacity((size.pow(3) * 3) as usize);
            for b in 0..size {
                for g in 0..size {
                    for r in 0..size {
                        let [r, g, b] =
                            [r, g, b].map(|n| ((n * 255 + (size - 1) / 2) / (size - 1)) as u8);
                        lut.extend(
                            a.apply([r, g, b, 255])[..3]
                                .iter()
                                .map(|&v| f32::from(v) / 255.),
                        );
                    }
                }
            }
            Adjustment::ColorLookup {
                name: adjust::NAMES[a.kind].into(),
                lut: Some(Arc::new(lut)),
                size,
                tetrahedral: true,
                dither: false,
                source: None,
            }
        }
    }
}
