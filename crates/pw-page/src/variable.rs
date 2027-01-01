//! Makes an ordinary font of one weight from a variable font (one file in which the weight changes
//! continuously).
//!
//! Typesetting, the screen, PDF and EPUB all read fonts at their default weight. The default of a variable
//! font can be the thinnest (100 for the Noto Sans JP that comes with Windows), so it is fixed to the weight
//! in use before it is passed on.

use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::TableProvider;
use skrifa::string::StringId;
use skrifa::{FontRef, GlyphId, MetadataProvider, Tag};

use crate::xhtml::{face_tables, join_tables};

/// Tables not needed after fixing (how the weight and so on change, the locations of glyphs, hints, the
/// signature).
const DROPPED: [&[u8; 4]; 20] = [
    b"fvar", b"gvar", b"avar", b"HVAR", b"VVAR", b"MVAR", b"STAT", b"cvar", b"CFF2", b"glyf", b"loca", b"cvt ", b"fpgm", b"prep", b"hdmx", b"LTSH",
    b"VDMX", b"DSIG", b"hmtx", b"gasp",
];

/// A fixed font.
pub struct Instance {
    /// A font file with one face (TrueType).
    pub data: Vec<u8>,
    pub weight: u16,
}

/// Whether it is a variable font.
pub fn is_variable(data: &[u8], index: u32) -> bool {
    FontRef::from_index(data, index).is_ok_and(|f| f.fvar().is_ok())
}

/// Makes an ordinary font with the weight `weight` (the nearest one available; the other axes stay at their
/// defaults) from a variable font. `None` if it is not a variable font or some part cannot be read.
pub fn instance(data: &[u8], index: u32, weight: u16) -> Option<Instance> {
    let font = FontRef::from_index(data, index).ok()?;
    font.fvar().ok()?;
    let axis = font.axes().iter().find(|a| a.tag() == Tag::new(b"wght"));
    // Broken fonts with a reversed range are not used (the calculation on the reading side would crash too)
    if font.axes().iter().any(|a| a.min_value() > a.max_value()) {
        return None;
    }
    let value = axis.as_ref().map(|a| f32::from(weight).clamp(a.min_value(), a.max_value()));
    let location = font.axes().location(value.map(|v| ("wght", v)));
    let at = LocationRef::from(&location);
    let weight = value.map_or_else(|| font.os2().map_or(400, |t| t.us_weight_class()), |v| v.round() as u16);

    let count = font.maxp().ok()?.num_glyphs();
    let (outlines, metrics) = (font.outline_glyphs(), font.glyph_metrics(Size::unscaled(), at));
    let (mut glyf, mut loca, mut hmtx) = (Vec::new(), Vec::new(), Vec::new());
    let mut vmtx = Vertical::of(&font);
    let (mut bounds, mut max_points, mut max_contours, mut max_advance) = (None::<[i16; 4]>, 0, 0, 0u16);
    for id in 0..count {
        let id = GlyphId::from(id);
        loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
        let mut pen = Quads::default();
        if let Some(g) = outlines.get(id) {
            g.draw(DrawSettings::unhinted(Size::unscaled(), at), &mut pen).ok()?;
        }
        let advance = metrics.advance_width(id)?.round().clamp(0.0, 65535.0) as u16;
        max_advance = max_advance.max(advance);
        let shape = pen.finish();
        hmtx.extend_from_slice(&advance.to_be_bytes());
        hmtx.extend_from_slice(&shape.as_ref().map_or(0, |s| s.bounds[0]).to_be_bytes());
        if let Some(v) = &mut vmtx {
            v.push(id, shape.as_ref().map(|s| s.bounds[3]));
        }
        let Some(s) = shape else { continue };
        let b = bounds.get_or_insert(s.bounds);
        *b = [b[0].min(s.bounds[0]), b[1].min(s.bounds[1]), b[2].max(s.bounds[2]), b[3].max(s.bounds[3])];
        max_points = max_points.max(s.points);
        max_contours = max_contours.max(s.contours);
        glyf.extend_from_slice(&s.data);
        glyf.resize(glyf.len().next_multiple_of(4), 0);
    }
    loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());

    let mut tables = face_tables(data, index)?;
    tables.retain(|(t, _)| !DROPPED.contains(&t));
    for (tag, d) in &mut tables {
        match &*tag {
            b"head" => {
                for (i, v) in bounds.unwrap_or_default().into_iter().enumerate() {
                    put(d, 36 + i * 2, v as u16)?;
                }
                let style = get(d, 44)? & !1;
                put(d, 44, style | u16::from(weight >= 600))?;
                put(d, 50, 1)?;
            }
            b"hhea" => {
                put(d, 10, max_advance)?;
                put(d, 34, count)?;
            }
            b"vhea" if vmtx.is_some() => put(d, 34, count)?,
            b"vmtx" => {
                if let Some(v) = vmtx.take() {
                    *d = v.out;
                }
            }
            b"maxp" => {
                *d = 0x0001_0000u32.to_be_bytes().to_vec();
                // Composite glyphs and hints are not used
                for v in [count, max_points, max_contours, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0] {
                    d.extend_from_slice(&v.to_be_bytes());
                }
            }
            b"OS/2" => {
                put(d, 4, weight)?;
                // The bold and regular flags
                let style = get(d, 62)? & !0x61;
                put(d, 62, style | if weight >= 600 { 0x20 } else { 0x40 })?;
            }
            // Use the version without the table of values that change with the weight
            b"GDEF" if get(d, 2)? >= 3 => put(d, 2, 2)?,
            b"GSUB" | b"GPOS" => put(d, 2, 0)?,
            b"name" => *d = names(&font, weight)?,
            _ => {}
        }
    }
    tables.extend([(*b"glyf", glyf), (*b"loca", loca), (*b"hmtx", hmtx)]);
    Some(Instance { data: join_tables(0x0001_0000, tables), weight })
}

fn get(d: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(d.get(at..at + 2)?.try_into().ok()?))
}

fn put(d: &mut [u8], at: usize, v: u16) -> Option<()> {
    d.get_mut(at..at + 2)?.copy_from_slice(&v.to_be_bytes());
    Some(())
}

/// Advances for vertical writing. The space above is corrected so that the origin for vertical writing does
/// not move when the top of a glyph changes.
struct Vertical<'a> {
    font: &'a FontRef<'a>,
    out: Vec<u8>,
}

impl<'a> Vertical<'a> {
    fn of(font: &'a FontRef<'a>) -> Option<Self> {
        font.vmtx().ok()?;
        Some(Self { font, out: Vec::new() })
    }

    fn push(&mut self, id: GlyphId, top: Option<i16>) {
        let t = self.font.vmtx().ok();
        let advance = t.as_ref().and_then(|t| t.advance(id)).unwrap_or(0);
        let old = t.as_ref().and_then(|t| t.side_bearing(id)).unwrap_or(0);
        let old_top = || Some(self.font.loca(None).ok()?.get_glyf(id, &self.font.glyf().ok()?).ok()??.y_max());
        let bearing = top.and_then(|top| Some(old.saturating_add(old_top()?).saturating_sub(top))).unwrap_or(old);
        self.out.extend_from_slice(&advance.to_be_bytes());
        self.out.extend_from_slice(&bearing.to_be_bytes());
    }
}

/// The name table. Names that contain the weight get the fixed weight (used in PDF, and to refer by name to
/// fonts on other devices).
fn names(font: &FontRef, weight: u16) -> Option<Vec<u8>> {
    let first = |id: StringId| font.localized_strings(id).english_or_first().map(|s| s.to_string());
    let style = font
        .named_instances()
        .iter()
        .find(|i| {
            i.user_coords().zip(font.axes().iter()).all(|(v, a)| if a.tag() == Tag::new(b"wght") { v.round() == f32::from(weight) } else { v == a.default_value() })
        })
        .and_then(|i| first(i.subfamily_name_id()))
        .unwrap_or_else(|| match weight {
            400 => "Regular".into(),
            700 => "Bold".into(),
            w => w.to_string(),
        });
    let family = first(StringId::TYPOGRAPHIC_FAMILY_NAME).or_else(|| first(StringId::FAMILY_NAME))?;
    let prefix = first(StringId::VARIATIONS_POSTSCRIPT_NAME_PREFIX).unwrap_or_else(|| family.chars().filter(char::is_ascii_alphanumeric).collect());
    let plain = if weight >= 600 { "Bold" } else { "Regular" };
    let new = [
        (StringId::FAMILY_NAME, family.clone()),
        (StringId::SUBFAMILY_NAME, plain.into()),
        (StringId::FULL_NAME, format!("{family} {style}")),
        (StringId::POSTSCRIPT_NAME, format!("{prefix}-{}", style.replace(' ', ""))),
        (StringId::TYPOGRAPHIC_FAMILY_NAME, family.clone()),
        (StringId::TYPOGRAPHIC_SUBFAMILY_NAME, style),
    ];
    // (platform, encoding, language, number, text). Names without the weight (the license, family names in
    // each language and so on) stay as they are
    let table = font.name().ok()?;
    let data = table.string_data();
    let mut rows: Vec<(u16, u16, u16, u16, Vec<u8>)> = Vec::new();
    for r in table.name_record() {
        // The names in English, Japanese and so on are in 3 (Windows)
        if r.platform_id() != 3 || r.language_id() >= 0x8000 {
            continue;
        }
        let id = r.name_id();
        let stale = [StringId::SUBFAMILY_NAME, StringId::FULL_NAME, StringId::POSTSCRIPT_NAME, StringId::TYPOGRAPHIC_SUBFAMILY_NAME, StringId::UNIQUE_ID];
        if stale.contains(&id) || (r.language_id() == 0x409 && new.iter().any(|n| n.0 == id)) {
            continue;
        }
        let Ok(s) = r.string(data) else { continue };
        rows.push((3, r.encoding_id(), r.language_id(), id.to_u16(), s.chars().collect::<String>().encode_utf16().flat_map(u16::to_be_bytes).collect()));
    }
    rows.extend(new.into_iter().map(|(id, s)| (3, 1, 0x409, id.to_u16(), s.encode_utf16().flat_map(u16::to_be_bytes).collect())));
    rows.sort_by_key(|a| (a.0, a.1, a.2, a.3));
    let mut out = Vec::new();
    for v in [0, rows.len() as u16, 6 + 12 * rows.len() as u16] {
        out.extend_from_slice(&v.to_be_bytes());
    }
    let mut text = Vec::new();
    for (p, e, l, n, s) in rows {
        let at = u16::try_from(text.len()).ok()?;
        for v in [p, e, l, n, s.len() as u16, at] {
            out.extend_from_slice(&v.to_be_bytes());
        }
        text.extend(s);
    }
    out.extend(text);
    Some(out)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// The total width of the black parts of a glyph (the average length over 40 slices of y = 0 to 800). A
    /// rough measure of weight.
    fn ink(data: &[u8], index: u32, c: char) -> f32 {
        let face = crate::Face::new(data, index).unwrap();
        let map = crate::render_line(&face, &c.to_string(), 200.0).unwrap();
        map.pixels().iter().map(|p| f32::from(p.alpha()) / 255.0).sum()
    }

    /// A fixed font has the weight asked for, and its characters, vertical forms and names remain.
    #[test]
    fn instances_have_the_weight_asked_for() {
        let dir = std::path::PathBuf::from(std::env::var("WINDIR").unwrap()).join("Fonts");
        let mut seen = 0;
        for (file, c) in [("NotoSansJP-VF.ttf", '永'), ("NotoSerifJP-VF.ttf", '永'), ("bahnschrift.ttf", 'H'), ("CascadiaCode.ttf", 'H'), ("SitkaVF.ttf", 'H')] {
            let Ok(d) = std::fs::read(dir.join(file)) else { continue };
            seen += 1;
            assert!(is_variable(&d, 0), "{file}");
            let start = std::time::Instant::now();
            let (r, b) = (instance(&d, 0, 400).unwrap(), instance(&d, 0, 700).unwrap());
            eprintln!("{file} {:?} {} → {}", start.elapsed(), d.len(), r.data.len());
            assert_eq!((r.weight, b.weight), (400, 700), "{file}");
            assert!(ink(&b.data, 0, c) > ink(&r.data, 0, c) * 1.15, "{file}");
            let (old, font) = (FontRef::new(&d).unwrap(), FontRef::new(&r.data).unwrap());
            assert!(!is_variable(&r.data, 0));
            let place = old.axes().location([("wght", 400.0)]);
            let at = LocationRef::from(&place);
            assert_eq!(old.charmap().mappings().count(), font.charmap().mappings().count());
            // Advances and glyph bounds match the original read at 400 to within 1 unit
            let (m, n) = (old.glyph_metrics(Size::unscaled(), at), font.glyph_metrics(Size::unscaled(), LocationRef::default()));
            for g in (0..old.maxp().unwrap().num_glyphs()).step_by(7).map(GlyphId::from) {
                assert!((m.advance_width(g).unwrap() - n.advance_width(g).unwrap()).abs() <= 0.5, "{file} {g}");
                let (mut a, mut z) = (Quads::default(), Quads::default());
                old.outline_glyphs().get(g).unwrap().draw(DrawSettings::unhinted(Size::unscaled(), at), &mut a).unwrap();
                font.outline_glyphs().get(g).unwrap().draw(DrawSettings::unhinted(Size::unscaled(), LocationRef::default()), &mut z).unwrap();
                let (a, z) = (a.finish().map(|s| s.bounds), z.finish().map(|s| s.bounds));
                assert_eq!(a, z, "{file} {g}");
            }
            let full = |d: &[u8]| crate::Face::new(d, 0).unwrap().names(StringId::FULL_NAME);
            assert!(full(&b.data)[0].ends_with("Bold"), "{:?}", full(&b.data));
            assert_eq!(crate::Face::new(&b.data, 0).unwrap().embedding(), crate::Face::new(&d, 0).unwrap().embedding());
            assert_eq!(font.gsub().is_ok(), old.gsub().is_ok());
            // What was taken out of here can be read too
            let part = crate::Font { data: r.data.into(), index: 0, family: "x".into(), weight: 400, generic: None, outline_in_xhtml: false };
            let sub = crate::font_subset(&part, &[c].into()).unwrap();
            assert!(sub.len() < 150_000, "{file} {}", sub.len());
            assert!((ink(&sub, 0, c) - ink(&part.data, 0, c)).abs() < 1.0);
        }
        if seen == 0 {
            crate::may_skip("可変フォント");
        }
    }

    #[test]
    fn plain_fonts_are_left_alone() {
        let Ok(d) = std::fs::read(r"C:\Windows\Fonts\consola.ttf") else { return crate::may_skip("consola.ttf") };
        assert!(!is_variable(&d, 0) && instance(&d, 0, 400).is_none());
    }
}

/// The outline of a glyph (quadratic curves).
#[derive(Default)]
struct Quads {
    /// The points of each contour (the position, and whether it is on the line).
    contours: Vec<Vec<(f32, f32, bool)>>,
    from: (f32, f32),
}

struct Shape {
    data: Vec<u8>,
    bounds: [i16; 4],
    points: u16,
    contours: u16,
}

impl Quads {
    fn add(&mut self, x: f32, y: f32, on: bool) {
        if let Some(c) = self.contours.last_mut() {
            c.push((x.round(), y.round(), on));
        }
        if on {
            self.from = (x, y);
        }
    }

    fn finish(self) -> Option<Shape> {
        let mut contours = Vec::new();
        for mut c in self.contours {
            // The last point is the same as the first
            if c.len() > 1 && c[0] == c[c.len() - 1] {
                c.pop();
            }
            let n = c.len();
            // A point exactly halfway between the points on both sides means the same if it is left out
            let implied = |i: usize| {
                let (a, p, b) = (c[(i + n - 1) % n], c[i], c[(i + 1) % n]);
                p.2 && !a.2 && !b.2 && (p.0 - (a.0 + b.0) / 2.0).abs() <= 0.5 && (p.1 - (a.1 + b.1) / 2.0).abs() <= 0.5
            };
            // The first point stays
            let c: Vec<_> = (0..n).filter(|i| *i == 0 || !implied(*i)).map(|i| c[i]).collect();
            if c.len() > 1 {
                contours.push(c);
            }
        }
        let all = || contours.iter().flatten();
        let points = u16::try_from(all().count()).ok().filter(|n| *n > 0)?;
        let edge = |f: fn(f32, f32) -> f32, y: bool| all().map(|p| if y { p.1 } else { p.0 }).reduce(f).unwrap_or(0.0) as i16;
        let bounds = [edge(f32::min, false), edge(f32::min, true), edge(f32::max, false), edge(f32::max, true)];
        let mut data = Vec::new();
        for v in [contours.len() as i16, bounds[0], bounds[1], bounds[2], bounds[3]] {
            data.extend_from_slice(&v.to_be_bytes());
        }
        let mut end = 0;
        for c in &contours {
            end += c.len() as u16;
            data.extend_from_slice(&(end - 1).to_be_bytes());
        }
        data.extend_from_slice(&[0, 0]);
        let (mut flags, mut xs, mut ys) = (Vec::<u8>::new(), Vec::new(), Vec::new());
        let mut at = (0, 0);
        for (i, p) in all().enumerate() {
            let here = (p.0 as i32, p.1 as i32);
            // The first point gets the flag that contours overlap
            let mut f = u8::from(p.2) | if i == 0 { 0x40 } else { 0 };
            let mut delta = |v: i32, out: &mut Vec<u8>, short: u8, same: u8| match v {
                0 => f |= same,
                -255..=255 => {
                    f |= short | if v > 0 { same } else { 0 };
                    out.push(v.unsigned_abs() as u8);
                }
                _ => out.extend_from_slice(&(v as i16).to_be_bytes()),
            };
            delta(here.0 - at.0, &mut xs, 0x02, 0x10);
            delta(here.1 - at.1, &mut ys, 0x04, 0x20);
            at = here;
            flags.push(f);
        }
        // Repeated flags are written as a count
        let mut i = 0;
        while i < flags.len() {
            let n = flags[i..].iter().take(256).take_while(|f| **f == flags[i]).count();
            if n > 2 {
                data.extend_from_slice(&[flags[i] | 0x08, (n - 1) as u8]);
            } else {
                data.extend_from_slice(&flags[i..i + n]);
            }
            i += n;
        }
        data.extend(xs);
        data.extend(ys);
        Some(Shape { data, bounds, points, contours: contours.len() as u16 })
    }
}

impl OutlinePen for Quads {
    fn move_to(&mut self, x: f32, y: f32) {
        self.contours.push(Vec::new());
        self.add(x, y, true);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.add(x, y, true);
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.add(cx, cy, false);
        self.add(x, y, true);
    }

    /// Cubic curves (CFF2) are split into four and turned into quadratic curves.
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        const N: u8 = 4;
        let (p, a, b, q) = (self.from, (ax, ay), (bx, by), (x, y));
        let point = |t: f32, f: fn((f32, f32)) -> f32| {
            let u = 1.0 - t;
            u * u * u * f(p) + 3.0 * u * u * t * f(a) + 3.0 * u * t * t * f(b) + t * t * t * f(q)
        };
        let slope = |t: f32, f: fn((f32, f32)) -> f32| {
            let u = 1.0 - t;
            3.0 * (u * u * (f(a) - f(p)) + 2.0 * u * t * (f(b) - f(a)) + t * t * (f(q) - f(b)))
        };
        let step = 1.0 / f32::from(N);
        for i in 0..N {
            let (s, e) = (f32::from(i) * step, f32::from(i + 1) * step);
            // The nearest quadratic control point from the cubic control points at both ends
            let c = |f: fn((f32, f32)) -> f32| (point(s, f) + point(e, f)) / 2.0 + (slope(s, f) - slope(e, f)) * step / 4.0;
            self.add(c(|v| v.0), c(|v| v.1), false);
            let end = if i + 1 == N { q } else { (point(e, |v| v.0), point(e, |v| v.1)) };
            self.add(end.0, end.1, true);
        }
    }

    fn close(&mut self) {}
}
