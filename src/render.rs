// SPDX-License-Identifier: GPL-3.0-only
// P-touch tape geometry informed by ptouch-print; see NOTICE and PROTOCOL.md.
use crate::matrix;
use anyhow::{anyhow, bail, ensure, Context, Result};
use fontdue::{Font, FontSettings};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::PathBuf,
};
pub const TAPES: [(f64, usize, usize); 6] = [
    (3.5, 24, 18),
    (6., 32, 28),
    (9., 52, 44),
    (12., 76, 64),
    (18., 120, 96),
    (24., 128, 120),
];
pub fn tape(w: f64) -> Result<(usize, usize)> {
    TAPES
        .iter()
        .find(|x| x.0 == w)
        .map(|x| (x.1, x.2))
        .ok_or_else(|| anyhow!("Unsupported tape width {w}"))
}
fn max_chars() -> usize {
    120
}
fn min_size() -> usize {
    9
}
fn max_size() -> usize {
    100
}
fn module() -> usize {
    3
}
fn quiet() -> usize {
    2
}
fn sans() -> String {
    "sans".into()
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Field {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub example: String,
    #[serde(default, rename = "default")]
    pub default_value: String,
    #[serde(default = "max_chars")]
    pub max_chars: usize,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Element {
    #[serde(rename = "type")]
    kind: String,
    #[serde(rename = "box")]
    bounds: [f64; 4],
    #[serde(default)]
    value: String,
    #[serde(default)]
    field: String,
    #[serde(default = "sans")]
    font: String,
    #[serde(default)]
    align: String,
    #[serde(default)]
    white: bool,
    #[serde(default = "min_size")]
    min_size: usize,
    #[serde(default = "max_size")]
    max_size: usize,
    #[serde(default = "module")]
    module: usize,
    #[serde(default = "quiet")]
    quiet: usize,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Template {
    pub id: String,
    pub name: String,
    pub description: String,
    pub tapes: Vec<f64>,
    pub default_tape: f64,
    pub length_mm: f64,
    pub min_length_mm: f64,
    pub max_length_mm: f64,
    pub fields: Vec<Field>,
    elements: Vec<Element>,
}
#[derive(Clone, Deserialize, Serialize)]
pub struct Job {
    pub template: String,
    #[serde(default)]
    pub tape: Option<f64>,
    #[serde(default)]
    pub length: Option<f64>,
    #[serde(default)]
    pub fields: BTreeMap<String, String>,
}
fn valid_id(id: &str) -> bool {
    id.len() <= 64
        && !id.is_empty()
        && id.as_bytes()[0].is_ascii_lowercase()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}
fn expand(s: &str, v: &BTreeMap<String, String>) -> Result<String> {
    let mut out = String::new();
    let mut rest = s;
    while let Some((head, tail)) = rest.split_once('{') {
        ensure!(!head.contains('}'), "Invalid placeholder");
        out.push_str(head);
        let (key, after) = tail
            .split_once('}')
            .ok_or_else(|| anyhow!("Unclosed placeholder"))?;
        out.push_str(v.get(key).ok_or_else(|| anyhow!("Unknown field {key}"))?);
        rest = after;
    }
    ensure!(!rest.contains('}'), "Invalid placeholder");
    out.push_str(rest);
    Ok(out)
}
fn validate(t: &Template) -> Result<()> {
    ensure!(
        t.fields.len() <= 40 && t.name.len() <= 160 && t.description.len() <= 1000,
        "Template metadata too large"
    );
    ensure!(valid_id(&t.id), "Invalid template ID");
    ensure!(
        !t.tapes.is_empty() && t.tapes.contains(&t.default_tape),
        "Invalid tape list"
    );
    for &w in &t.tapes {
        tape(w)?;
    }
    ensure!(
        8. <= t.min_length_mm
            && t.min_length_mm <= t.length_mm
            && t.length_mm <= t.max_length_mm
            && t.max_length_mm <= 300.,
        "Invalid length range"
    );
    let mut ids = HashSet::new();
    let mut vals = BTreeMap::new();
    for f in &t.fields {
        ensure!(
            valid_id(&f.id) && ids.insert(&f.id) && f.max_chars <= 1000,
            "Invalid or duplicate field"
        );
        vals.insert(f.id.clone(), String::new());
    }
    ensure!(
        !t.elements.is_empty() && t.elements.len() <= 100,
        "Invalid element count"
    );
    for e in &t.elements {
        let [x, y, w, h] = e.bounds;
        ensure!(
            x >= 0. && y >= 0. && w > 0. && h > 0. && x + w <= 1.000001 && y + h <= 1.000001,
            "Invalid element box"
        );
        match e.kind.as_str() {
            "rect" => {}
            "text" => {
                ensure!(
                    ["sans", "sans-bold", "mono", "mono-bold"].contains(&e.font.as_str()),
                    "Unknown font"
                );
                ensure!(
                    ["", "center", "left"].contains(&e.align.as_str()),
                    "Unknown alignment"
                );
                expand(&e.value, &vals)?;
                ensure!(
                    e.min_size > 0 && e.min_size <= e.max_size && e.max_size <= 256,
                    "Invalid font size"
                );
            }
            "matrix" => {
                ensure!(
                    vals.contains_key(&e.field)
                        && (2..=8).contains(&e.module)
                        && (1..=4).contains(&e.quiet),
                    "Invalid matrix element"
                );
            }
            _ => bail!("Unknown element type"),
        }
    }
    Ok(())
}
const BUILTINS: &[&str] = &[
    include_str!("../templates/text.json"),
    include_str!("../templates/microbiology.json"),
    include_str!("../templates/archive.json"),
    include_str!("../templates/dna.json"),
    include_str!("../templates/reagent.json"),
    include_str!("../templates/cable.json"),
    include_str!("../templates/location.json"),
    include_str!("../templates/date.json"),
    include_str!("../templates/aliquot.json"),
];
fn builtin_templates() -> Result<BTreeMap<String, Template>> {
    let mut ts = BTreeMap::new();
    for s in BUILTINS {
        let t: Template = serde_json::from_str(s)?;
        validate(&t)?;
        ts.insert(t.id.clone(), t);
    }
    Ok(ts)
}
fn template_dir() -> PathBuf {
    std::env::var_os("DRUCKWERK_TEMPLATES")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(
                std::env::var_os("HOME")
                    .or_else(|| std::env::var_os("USERPROFILE"))
                    .unwrap_or_default(),
            )
            .join(".config/druckwerk/templates")
        })
}
pub fn builtin_ids() -> Result<Vec<String>> {
    Ok(builtin_templates()?.into_keys().collect())
}
fn all_templates() -> Result<BTreeMap<String, Template>> {
    let mut ts = builtin_templates()?;
    let dir = template_dir();
    if dir.exists() {
        for e in fs::read_dir(dir)? {
            let p = e?.path();
            if p.extension().and_then(|v| v.to_str()) == Some("json") {
                let t: Template = serde_json::from_slice(&fs::read(&p)?)
                    .with_context(|| format!("Template {}", p.display()))?;
                validate(&t)?;
                ts.insert(t.id.clone(), t);
            }
        }
    }
    Ok(ts)
}
// Archive is a reversible visibility flag; neither built-in nor custom JSON is removed.
fn archive_dir() -> PathBuf {
    template_dir().join(".archived")
}
fn marker(id: &str) -> PathBuf {
    archive_dir().join(id)
}
fn is_archived(id: &str) -> bool {
    marker(id).is_file()
}
fn template_lock() -> Result<fs::File> {
    let dir = template_dir();
    fs::create_dir_all(&dir)?;
    let f = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join(".templates.lock"))?;
    fs2::FileExt::lock_exclusive(&f)?;
    Ok(f)
}
pub fn templates() -> Result<BTreeMap<String, Template>> {
    let mut ts = all_templates()?;
    ts.retain(|id, _| !is_archived(id));
    Ok(ts)
}
pub fn template_catalog() -> Result<Value> {
    let _guard = template_lock()?;
    let mut active = Vec::new();
    let mut archived = Vec::new();
    for (id, t) in all_templates()? {
        if is_archived(&id) {
            archived.push(t);
        } else {
            active.push(t);
        }
    }
    Ok(
        json!({"templates":active,"archived_templates":archived,"builtin_ids":builtin_ids()?,"tapes":TAPES.iter().map(|t|t.0).collect::<Vec<_>>()}),
    )
}
fn set_archive_in(
    dir: &std::path::Path,
    ts: &BTreeMap<String, Template>,
    id: &str,
    archived: bool,
) -> Result<Value> {
    ensure!(valid_id(id), "Invalid template ID");
    ensure!(ts.contains_key(id), "Unknown template {id}");
    let path = dir.join(id);
    if archived && !path.is_file() {
        ensure!(
            ts.keys()
                .filter(|k| !dir.join(k.as_str()).is_file())
                .count()
                > 1,
            "Keep at least one active template"
        );
        fs::create_dir_all(dir)?;
        fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)?
            .sync_all()?;
    } else if !archived && path.is_file() {
        fs::remove_file(&path)?;
    }
    Ok(json!({"id":id,"status":if archived{"archived"}else{"restored"}}))
}
pub fn set_archived(id: &str, archived: bool) -> Result<Value> {
    let _guard = template_lock()?;
    set_archive_in(&archive_dir(), &all_templates()?, id, archived)
}
pub fn draft(t: &Template) -> Result<(Raster, Value)> {
    validate(t)?;
    let fields = t
        .fields
        .iter()
        .map(|f| {
            (
                f.id.clone(),
                if f.example.is_empty() {
                    f.default_value.clone()
                } else {
                    f.example.clone()
                },
            )
        })
        .collect();
    let job = Job {
        template: t.id.clone(),
        tape: Some(t.default_tape),
        length: Some(t.length_mm),
        fields,
    };
    render_with(t, &job)
}
pub fn save_template(t: &Template, overwrite: bool) -> Result<Value> {
    use std::io::Write;
    validate(t)?;
    ensure!(
        !builtin_templates()?.contains_key(&t.id),
        "Built-in IDs are reserved; clone with a new ID"
    );
    draft(t)?;
    let _guard = template_lock()?;
    ensure!(
        !is_archived(&t.id),
        "Restore archived template before editing, or choose another ID"
    );
    let dir = template_dir();
    fs::create_dir_all(&dir)?;
    let p = dir.join(format!("{}.json", t.id));
    let tmp = dir.join(format!(".{}.{}.tmp", t.id, rand::random::<u64>()));
    let result = (|| -> Result<()> {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        f.write_all(&serde_json::to_vec_pretty(t)?)?;
        f.sync_all()?;
        if overwrite {
            if p.exists() {
                let history = dir.join(".history");
                fs::create_dir_all(&history)?;
                let backup = history.join(format!(
                    "{}.{}.{}.json",
                    t.id,
                    chrono::Utc::now().format("%Y%m%dT%H%M%S"),
                    rand::random::<u64>()
                ));
                fs::hard_link(&p, backup)
                    .context("Could not preserve previous template revision")?;
            }
            fs::rename(&tmp, &p)?;
        } else {
            fs::hard_link(&tmp,&p).context("Template already exists or could not be saved; choose another ID or explicitly enable overwrite")?;
        }
        Ok(())
    })();
    let _ = fs::remove_file(&tmp);
    result?;
    Ok(json!({"id":t.id,"status":"saved"}))
}
fn load_font(kind: &str) -> Result<Font> {
    let name = match kind {
        "sans" => "DejaVuSans.ttf",
        "sans-bold" => "DejaVuSans-Bold.ttf",
        "mono" => "DejaVuSansMono.ttf",
        "mono-bold" => "DejaVuSansMono-Bold.ttf",
        _ => bail!("Unknown font {kind}"),
    };
    let home = PathBuf::from(
        std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .unwrap_or_default(),
    );
    let mut dirs = vec![
        home.join("Library/Fonts"),
        PathBuf::from("/Library/Fonts"),
        PathBuf::from("/usr/share/fonts/truetype/dejavu"),
        PathBuf::from("/opt/homebrew/share/fonts"),
        PathBuf::from("/usr/local/share/fonts"),
    ];
    if let Some(p) = std::env::var_os("DRUCKWERK_FONT_DIR") {
        dirs.insert(0, p.into());
    }
    for dir in dirs {
        if let Ok(bytes) = fs::read(dir.join(name)) {
            return Font::from_bytes(bytes, FontSettings::default())
                .map_err(|e| anyhow!("Font error: {e}"));
        }
    }
    bail!("Font {name} not found. Install DejaVu fonts or set DRUCKWERK_FONT_DIR")
}
#[derive(Clone, Debug)]
pub struct Raster {
    pub w: usize,
    pub h: usize,
    pub pixels: Vec<u8>,
}
impl Raster {
    pub fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            pixels: vec![255; w * h],
        }
    }
    pub fn set(&mut self, x: usize, y: usize, p: u8) {
        self.pixels[y * self.w + x] = p;
    }
    pub fn get(&self, x: usize, y: usize) -> u8 {
        self.pixels[y * self.w + x]
    }
    pub fn png(&self) -> Result<Vec<u8>> {
        let stride = (self.w + 7) / 8;
        let mut packed = vec![0; stride * self.h];
        for y in 0..self.h {
            for x in 0..self.w {
                if self.get(x, y) != 0 {
                    packed[y * stride + x / 8] |= 128 >> (x % 8);
                }
            }
        }
        let mut out = vec![];
        {
            let mut enc = png::Encoder::new(&mut out, self.w as u32, self.h as u32);
            enc.set_color(png::ColorType::Grayscale);
            enc.set_depth(png::BitDepth::One);
            let mut writer = enc.write_header()?;
            writer.write_image_data(&packed)?;
        }
        Ok(out)
    }
}
// Rasterize glyphs relative to a common baseline, then tightly bound visible ink.
fn text_points(font: &Font, txt: &str, size: usize) -> Result<Vec<(i32, i32)>> {
    let mut pts = vec![];
    let mut pen = 0f32;
    for c in txt.chars() {
        ensure!(
            font.lookup_glyph_index(c) != 0,
            "Font lacks character {c:?}"
        );
        let (m, b) = font.rasterize(c, size as f32);
        for y in 0..m.height {
            for x in 0..m.width {
                if b[y * m.width + x] >= 128 {
                    pts.push((
                        pen.round() as i32 + m.xmin + x as i32,
                        -m.ymin - m.height as i32 + y as i32,
                    ));
                }
            }
        }
        pen += m.advance_width;
    }
    Ok(pts)
}
fn draw_text(
    a: &mut Raster,
    e: &Element,
    txt: &str,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
) -> Result<()> {
    if txt.is_empty() {
        return Ok(());
    }
    let font = load_font(&e.font)?;
    for size in (e.min_size..=e.max_size.min(h * 2)).rev() {
        let p = text_points(&font, txt, size)?;
        if p.is_empty() {
            continue;
        }
        let l = p.iter().map(|p| p.0).min().unwrap();
        let r = p.iter().map(|p| p.0).max().unwrap();
        let t = p.iter().map(|p| p.1).min().unwrap();
        let b = p.iter().map(|p| p.1).max().unwrap();
        let tw = (r - l + 1) as usize;
        let th = (b - t + 1) as usize;
        if tw <= w && th <= h {
            let dx = x + if e.align == "center" { (w - tw) / 2 } else { 0 };
            let dy = y + (h - th) / 2;
            for (px, py) in p {
                a.set(
                    dx + (px - l) as usize,
                    dy + (py - t) as usize,
                    if e.white { 255 } else { 0 },
                );
            }
            return Ok(());
        }
    }
    bail!("Text does not fit: {txt:?}. Shorten it or increase length.")
}
pub fn render(job: &Job) -> Result<(Raster, Value)> {
    let ts = templates()?;
    let t = ts
        .get(&job.template)
        .ok_or_else(|| anyhow!("Unknown template {}", job.template))?;
    render_with(t, job)
}
fn render_with(t: &Template, job: &Job) -> Result<(Raster, Value)> {
    let width = job.tape.unwrap_or(t.default_tape);
    let (height, safe) = tape(width)?;
    ensure!(
        t.tapes.contains(&width),
        "{} requires tape {:?} mm; selected {width} mm",
        t.id,
        t.tapes
    );
    let len = job.length.unwrap_or(t.length_mm);
    ensure!(
        len.is_finite() && len >= t.min_length_mm && len <= t.max_length_mm,
        "Artwork length must be {}-{} mm",
        t.min_length_mm,
        t.max_length_mm
    );
    let mut values = BTreeMap::new();
    for k in job.fields.keys() {
        ensure!(t.fields.iter().any(|f| &f.id == k), "Unknown field {k}");
    }
    for f in &t.fields {
        let mut v = job
            .fields
            .get(&f.id)
            .unwrap_or(&f.default_value)
            .trim()
            .to_owned();
        if v == "@today" && f.default_value == "@today" {
            v = chrono::Local::now().format("%Y-%m-%d").to_string();
        }
        ensure!(
            !v.chars().any(char::is_control)
                && v.chars().count() <= f.max_chars
                && (!f.required || !v.is_empty()),
            "Invalid or missing field {}",
            f.id
        );
        values.insert(f.id.clone(), v);
    }
    let total = (len * 180. / 25.4).round() as usize;
    let mut a = Raster::new(total - 8, safe);
    let mut reserved = vec![];
    for e in &t.elements {
        let [x, y, w, h] = e.bounds;
        let x0 = (x * a.w as f64).round() as usize;
        let y0 = (y * a.h as f64).round() as usize;
        let x1 = ((x + w) * a.w as f64).round() as usize;
        let y1 = ((y + h) * a.h as f64).round() as usize;
        ensure!(
            x1 > x0 && y1 > y0 && x1 <= a.w && y1 <= a.h,
            "Element too small or outside artwork"
        );
        let (bw, bh) = (x1 - x0, y1 - y0);
        match e.kind.as_str() {
            "rect" => {
                for y in y0..y1 {
                    for x in x0..x1 {
                        a.set(x, y, 0);
                    }
                }
            }
            "text" => draw_text(&mut a, e, expand(&e.value, &values)?.trim(), x0, y0, bw, bh)?,
            "matrix" => {
                let g = matrix::modules(&values[&e.field])?;
                let side = (16 + 2 * e.quiet) * e.module;
                ensure!(
                    side <= bw && side <= bh,
                    "Data Matrix with quiet zone does not fit"
                );
                let cx = x0 + (bw - side) / 2;
                let cy = y0 + (bh - side) / 2;
                let mut code = Raster::new(side, side);
                for r in 0..16 {
                    for c in 0..16 {
                        if g[r][c] {
                            for dy in 0..e.module {
                                for dx in 0..e.module {
                                    code.set(
                                        (c + e.quiet) * e.module + dx,
                                        (r + e.quiet) * e.module + dy,
                                        0,
                                    );
                                }
                            }
                        }
                    }
                }
                for y in 0..side {
                    for x in 0..side {
                        a.set(cx + x, cy + y, code.get(x, y));
                    }
                }
                reserved.push((cx, cy, code));
            }
            _ => unreachable!(),
        }
    }
    for (cx, cy, code) in reserved {
        for y in 0..code.h {
            for x in 0..code.w {
                ensure!(
                    a.get(cx + x, cy + y) == code.get(x, y),
                    "Content overlaps Data Matrix/quiet zone"
                );
            }
        }
    }
    let mut out = Raster::new(total, height);
    for y in 0..safe {
        for x in 0..a.w {
            out.set(x + 4, y + (height - safe) / 2, a.get(x, y));
        }
    }
    Ok((
        out,
        json!({"template":t.id,"tape_mm":width,"artwork_length_mm":(total as f64*25.4/180.*100.).round()/100.,"dots":[total,height],"dpi":180,"fields":values}),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wrong_tape() {
        let j = Job {
            template: "microbiology".into(),
            tape: Some(9.),
            length: None,
            fields: BTreeMap::new(),
        };
        assert!(render(&j)
            .unwrap_err()
            .to_string()
            .contains("requires tape"));
    }
    #[test]
    fn png_dimensions() {
        let a = Raster::new(9, 3);
        let p = a.png().unwrap();
        assert_eq!(&p[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(p[24], 1);
    }
}

#[cfg(test)]
mod builtin_tests {
    use super::*;
    #[test]
    fn nine_builtins_and_matrix_geometry() {
        let ts = builtin_templates().unwrap();
        assert_eq!(ts.len(), 9);
        for t in ts.values() {
            for &width in &t.tapes {
                let (_, safe) = tape(width).unwrap();
                for len in [t.min_length_mm, t.length_mm] {
                    let w = (len * 180. / 25.4).round() as usize - 8;
                    for e in &t.elements {
                        let [x, y, bw, bh] = e.bounds;
                        let dx = ((x + bw) * w as f64).round() as usize
                            - (x * w as f64).round() as usize;
                        let dy = ((y + bh) * safe as f64).round() as usize
                            - (y * safe as f64).round() as usize;
                        assert!(dx > 0 && dy > 0, "{} at {width}/{len}", t.id);
                        if e.kind == "matrix" {
                            let side = (16 + 2 * e.quiet) * e.module;
                            assert!(dx >= side && dy >= side, "{} at {width}/{len}", t.id);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod archive_tests {
    use super::*;
    #[test]
    fn archive_restore_and_keep_one() {
        let dir =
            std::env::temp_dir().join(format!("druckwerk-archive-test-{}", rand::random::<u64>()));
        let mut ts = builtin_templates().unwrap();
        ts.retain(|id, _| id == "text" || id == "microbiology");
        set_archive_in(&dir, &ts, "text", true).unwrap();
        assert!(dir.join("text").is_file());
        assert!(ts.contains_key("text"));
        assert!(set_archive_in(&dir, &ts, "microbiology", true).is_err());
        assert!(set_archive_in(&dir, &ts, "../escape", true).is_err());
        set_archive_in(&dir, &ts, "text", false).unwrap();
        assert!(!dir.join("text").exists());
        set_archive_in(&dir, &ts, "microbiology", true).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }
}
