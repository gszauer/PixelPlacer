use crate::{
    adjust::{self, Adjustment},
    model::*,
};
use flate2::read::GzDecoder;
#[cfg(test)]
use flate2::{Compression, write::GzEncoder};
use std::{io::Read, sync::Arc};

#[cfg(test)]
use std::io;
#[cfg(any(test, not(target_arch = "wasm32")))]
use std::io::Write;

const MAGIC: &[u8; 4] = b"1PPS";
pub const MAX_FILE: usize = 512 * 1024 * 1024;

#[cfg(test)]
struct LimitedWriter<W> {
    writer: W,
    remaining: usize,
}
#[cfg(test)]
impl<W: Write> Write for LimitedWriter<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.remaining {
            return Err(io::Error::other(
                "Expanded project exceeds the 512 MiB limit.",
            ));
        }
        let n = self.writer.write(bytes)?;
        self.remaining -= n;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}

#[cfg(test)]
pub fn encode(p: &Project) -> Result<Vec<u8>, String> {
    validate(p)?;
    let mut output = MAGIC.to_vec();
    output.extend_from_slice(&3u32.to_le_bytes());
    let mut zip = GzEncoder::new(output, Compression::fast());
    serde_json::to_writer(
        LimitedWriter {
            writer: &mut zip,
            remaining: MAX_FILE,
        },
        p,
    )
    .map_err(|e| e.to_string())?;
    zip.finish().map_err(|e| e.to_string())
}
pub fn decode(data: &[u8], name: &str) -> Result<Project, String> {
    let mut r = Reader(data);
    if r.take(4)? != MAGIC {
        return Err("This file is not a PixelPlacer project.".into());
    }
    let version = r.u32()?;
    let p = match version {
        1 | 2 => legacy(r, version, name)?,
        3 => {
            let mut json = Vec::new();
            GzDecoder::new(r.0)
                .take(MAX_FILE as u64 + 1)
                .read_to_end(&mut json)
                .map_err(|e| e.to_string())?;
            if json.len() > MAX_FILE {
                return Err("Expanded project is too large.".into());
            }
            serde_json::from_slice(&json).map_err(|e| e.to_string())?
        }
        _ => return Err(format!("Unsupported .pp file revision {version}.")),
    };
    validate(&p)?;
    Ok(p)
}
fn validate(p: &Project) -> Result<(), String> {
    dimensions(p.w, p.h)?;
    if !p.pixels_per_inch.is_finite() || p.pixels_per_inch <= 0. {
        return Err("Invalid document resolution.".into());
    }
    if p.layers.is_empty() || p.layers.len() > 2048 {
        return Err("Invalid layer count.".into());
    }
    for l in &p.layers {
        if !l.transform.0.iter().all(|n| n.is_finite() && n.abs() < 1e8)
            || !l.opacity.is_finite()
            || l.effects.len() > 128
        {
            return Err("Invalid layer properties.".into());
        }
        match &l.content {
            Content::Pixels(p)
                if p.tiles.iter().any(|(&key, b)| {
                    let (x, y) = Pixels::coords(key);
                    b.0.len() != TILE_BYTES
                        || x.unsigned_abs() > 1_000_000
                        || y.unsigned_abs() > 1_000_000
                }) =>
            {
                return Err("Invalid pixel tile.".into());
            }
            Content::Adjustment(a)
                if a.kind >= 10
                    || a.values.len() != adjust::controls(a.kind).len()
                    || !a.values.iter().all(|v| v.is_finite()) =>
            {
                return Err("Invalid adjustment parameters.".into());
            }
            Content::Text(t)
                if !t.size.is_finite()
                    || !(0.1..=4096.).contains(&t.size)
                    || t.value.len() > 1024 * 1024 =>
            {
                return Err("Invalid text layer.".into());
            }
            _ => {}
        }
    }
    Ok(())
}
fn legacy_text(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            let decoded = match chars.peek() {
                Some('n') => Some('\n'),
                Some('t') => Some('\t'),
                Some('\\') => Some('\\'),
                _ => None,
            };
            if let Some(d) = decoded {
                chars.next();
                out.push(d);
                continue;
            }
        }
        out.push(c);
    }
    out
}
struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let (value, rest) = self
            .0
            .split_at_checked(n)
            .ok_or("The .pp file is truncated.")?;
        self.0 = rest;
        Ok(value)
    }
    fn byte(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn float(&mut self) -> Result<f32, String> {
        let f = f32::from_bits(self.u32()?);
        if f.is_finite() {
            Ok(f)
        } else {
            Err("Invalid number in project.".into())
        }
    }
    fn string(&mut self) -> Result<String, String> {
        let n = self.u32()? as usize;
        String::from_utf8(self.take(n)?.to_vec()).map_err(|e| e.to_string())
    }
}
fn legacy(mut r: Reader, version: u32, name: &str) -> Result<Project, String> {
    let (w, h, count) = (r.u32()?, r.u32()?, r.u32()?);
    dimensions(w, h)?;
    if !(1..=2048).contains(&count) {
        return Err("Invalid legacy layer count.".into());
    }
    let mut doc = Project::new(name, w, h);
    doc.layers.clear();
    if version == 2 {
        let fonts = r.u32()?;
        if fonts > 1024 {
            return Err("Invalid font count.".into());
        }
        for _ in 0..fonts {
            let name = r.string()?;
            let n = r.u32()? as usize;
            doc.fonts.insert(name, Arc::new(Bytes(r.take(n)?.to_vec())));
        }
    }
    for _ in 0..count {
        let kind = r.byte()?;
        let name = r.string()?;
        let visible = r.byte()? != 0;
        let locked = r.byte()? != 0;
        let opacity = r.float()?;
        let blend = *BLENDS
            .get(r.byte()? as usize)
            .ok_or("Unknown blend mode.")?;
        let (pos, scale, rotation) = (
            [r.float()?, r.float()?],
            [r.float()?, r.float()?],
            r.float()?,
        );
        let content = match kind {
            0 => {
                let mut p = Pixels::default();
                let count = r.u32()? as usize;
                if count > r.0.len() / (TILE_BYTES + 8) {
                    return Err("Invalid legacy tile count.".into());
                }
                for _ in 0..count {
                    let (x, y) = (r.u32()? as i32, r.u32()? as i32);
                    let mut rgba = r.take(TILE_BYTES)?.to_vec();
                    for c in rgba.chunks_exact_mut(4) {
                        c.reverse();
                    }
                    p.tiles.insert(Pixels::key(x, y), Arc::new(Bytes(rgba)));
                }
                Content::Pixels(p)
            }
            1 => {
                let value = legacy_text(&r.string()?);
                let family = r.string()?;
                let size = r.u32()? as f32;
                let color = r.take(4)?.try_into().unwrap();
                Content::Text(Caption {
                    value,
                    family,
                    size,
                    color,
                    bold: r.byte()? != 0,
                    italic: r.byte()? != 0,
                    align: 0,
                })
            }
            2 => {
                let k = r.byte()? as usize;
                if k >= 10 {
                    return Err("Unknown legacy adjustment.".into());
                }
                let mut a = Adjustment::new(k);
                a.legacy_bw = k == 9;
                for v in &mut a.values {
                    *v = r.float()?;
                }
                Content::Adjustment(a)
            }
            _ => return Err(format!("Unknown legacy layer type {kind}.")),
        };
        let mut l = Layer::new(name, content);
        l.visible = visible;
        l.locked = locked;
        l.opacity = opacity;
        l.blend = blend;
        let pivot = if let Content::Text(t) = &l.content {
            let (w, h) = crate::render::text_size(t, &doc.fonts);
            [w / 2., h / 2.]
        } else {
            [w as f32 / 2., h as f32 / 2.]
        };
        l.transform = Matrix::scale(scale[0], scale[1])
            .then(Matrix::rotate(rotation))
            .around(pivot)
            .then(Matrix::translate(pos[0], pos[1]));
        l.pivot = pivot;
        l.smooth = true;
        doc.layers.push(l);
    }
    if !r.0.is_empty() {
        return Err("Unexpected data after the last legacy layer.".into());
    }
    Ok(doc)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn write_atomic(path: &std::path::Path, data: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(std::path::Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    tmp.write_all(data)
        .and_then(|()| tmp.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    tmp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}
