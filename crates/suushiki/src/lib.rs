//! # suushiki (数式, "math formula")
//!
//! Reads the LaTeX math notation (the commonly used part) and typesets it with a math font that has an
//! OpenType MATH table (Cambria Math, STIX Two Math, Latin Modern Math, New Computer Modern Math and so on).
//! Uses neither TeX nor JavaScript.
//!
//! The layout follows the OpenType MATH specification and the layout rules of MathML Core (raising and
//! lowering of scripts, fractions, radicals, large operators, stretchy delimiters, spacing between atoms).
//!
//! The output is a sequence of glyph IDs and positions ([`MathBox`]). It does not draw or make PDF.
//!
//! ```no_run
//! let data = std::fs::read("C:/Windows/Fonts/cambria.ttc").unwrap();
//! let font = suushiki::MathFont::new(&data, 1).unwrap();
//! let nodes = suushiki::parse(r"\frac{\sqrt{\pi}}{2}").unwrap();
//! let b = font.layout(&nodes, 10.0, true);
//! println!("width {} pt, height {} pt", b.width, b.ascent + b.descent);
//! ```

mod layout;
mod parse;

pub use parse::{Atom, Node, ParseError, Variant, parse};

/// What a typeset formula contains. Coordinates are in pt, with `y` pointing **down** from the baseline.
#[derive(Debug, Clone, PartialEq)]
pub enum MathItem {
    /// Glyph (position of the origin, and size). `ch` is the character the glyph stands for (for the parts of
    /// a stretched glyph, only the first part).
    Glyph { id: u16, x: f32, y: f32, size: f32, ch: Option<char> },
    /// Horizontal rule (fraction bar, line above a radical). `y` is its top.
    Rule { x: f32, y: f32, w: f32, h: f32 },
}

/// A typeset formula.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MathBox {
    pub width: f32,
    /// Height above the baseline.
    pub ascent: f32,
    /// Depth below the baseline.
    pub descent: f32,
    pub items: Vec<MathItem>,
}

impl MathBox {
    /// Moves the contents (`dy` points down).
    pub fn shift(&mut self, dx: f32, dy: f32) {
        for it in &mut self.items {
            match it {
                MathItem::Glyph { x, y, .. } | MathItem::Rule { x, y, .. } => {
                    *x += dx;
                    *y += dy;
                }
            }
        }
        self.ascent -= dy;
        self.descent += dy;
    }

    /// Puts a box to the right.
    fn append(&mut self, mut b: MathBox) {
        let x = self.width;
        b.shift(x, 0.0);
        self.width += b.width;
        self.ascent = self.ascent.max(b.ascent);
        self.descent = self.descent.max(b.descent);
        self.items.append(&mut b.items);
    }

    /// Overlays a positioned box (the width does not change).
    fn merge(&mut self, mut b: MathBox) {
        self.ascent = self.ascent.max(b.ascent);
        self.descent = self.descent.max(b.descent);
        self.items.append(&mut b.items);
    }
}

/// Math font.
pub struct MathFont<'a> {
    face: ttf_parser::Face<'a>,
}

impl<'a> MathFont<'a> {
    /// Reads a font with a MATH table. `None` if it has none.
    pub fn new(data: &'a [u8], index: u32) -> Option<Self> {
        let face = ttf_parser::Face::parse(data, index).ok()?;
        face.tables().math?.constants?;
        Some(Self { face })
    }

    /// Height of the math axis (pt): the height of fraction bars and of the center of operators.
    pub fn axis_height(&self, size: f32) -> f32 {
        let c = self.face.tables().math.and_then(|m| m.constants);
        c.map(|c| f32::from(c.axis_height().value) / f32::from(self.face.units_per_em()) * size).unwrap_or(size * 0.25)
    }

    /// Typesets. `size` is the character size (pt), and `display` is display style (larger operators, with
    /// limits above and below).
    pub fn layout(&self, nodes: &[Node], size: f32, display: bool) -> MathBox {
        let ctx = layout::Ctx::new(self.face.clone(), size).expect("MathFont::new で検査済み");
        layout::layout_root(&ctx, nodes, display)
    }

    /// Reads LaTeX and typesets it.
    pub fn layout_latex(&self, latex: &str, size: f32, display: bool) -> Result<MathBox, ParseError> {
        Ok(self.layout(&parse(latex)?, size, display))
    }
}
