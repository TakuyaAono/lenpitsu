//! The paragraph of the table of contents ([`BlockKind::Toc`]). It does not hold the texts of the headings or
//! the page numbers; they are made from the document each time it is shown. Only one in a document.

use crate::{Block, BlockKind, Document, Mode};

/// The settings of the table of contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Toc {
    /// The levels of headings to list (1 to 3; 3 goes down to small headings).
    pub depth: u8,
    /// Whether to show the title ("Contents").
    pub title: bool,
}

impl Default for Toc {
    fn default() -> Self {
        Self { depth: 3, title: true }
    }
}

/// One line of the table of contents.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TocLine {
    /// The number of the paragraph of the heading.
    pub block: usize,
    /// The level (1 to 3).
    pub level: u8,
    pub text: String,
}

impl BlockKind {
    pub fn toc(self) -> Option<Toc> {
        match self {
            BlockKind::Toc(t) => Some(t),
            _ => None,
        }
    }
}

impl Block {
    /// Whether it is a paragraph that has no text and is treated as one whole object (picture, table of
    /// contents).
    pub fn is_whole(&self) -> bool {
        self.picture().is_some() || self.kind().toc().is_some()
    }
}

impl Document {
    /// The number of the paragraph of the table of contents, and its settings.
    pub fn toc(&self) -> Option<(usize, Toc)> {
        self.blocks().iter().enumerate().find_map(|(i, b)| Some((i, b.kind().toc()?)))
    }

    /// The headings listed in the table of contents (down to level `depth`). Headings deeper than level 4
    /// count as level 3. Empty headings are not listed.
    pub fn toc_lines(&self, depth: u8) -> Vec<TocLine> {
        let line = |(i, b): (usize, &Block)| {
            let BlockKind::Heading(l) = b.kind() else { return None };
            let level = l.min(3);
            let text = (level <= depth).then(|| b.label()).filter(|t| !t.trim().is_empty())?;
            Some(TocLine { block: i, level, text })
        };
        self.blocks().iter().enumerate().filter_map(line).collect()
    }

    /// Whether it is a paragraph that is not shown in the current layout (the table of contents on manuscript
    /// paper; it is kept, not deleted).
    pub fn is_hidden(&self, i: usize) -> bool {
        self.mode == Mode::Genko && self.blocks().get(i).is_some_and(|b| b.kind().toc().is_some())
    }

    /// Whether a new page really starts before paragraph `i`. The page break of a paragraph that is not shown
    /// applies to the next paragraph.
    pub fn page_break_shown(&self, i: usize) -> bool {
        let Some(b) = i.checked_sub(1).filter(|p| self.is_hidden(*p)) else {
            return !self.is_hidden(i) && self.page_break_at(i);
        };
        b > 0 && (self.page_break_at(i) || self.page_break_at(b))
    }

    /// The title of the table of contents (in the language of the document).
    pub fn toc_title(&self) -> &'static str {
        let l = self.meta.language.to_ascii_lowercase();
        match l.split('-').next().unwrap_or_default() {
            "" | "ja" => "目次",
            "zh" => "目录",
            _ => "Contents",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BlockAttrs, IdGen, Mark, MarkKind, OBJECT};

    fn doc(kinds: &[(BlockKind, &str)]) -> Document {
        let mut m = Document::with_id_gen(IdGen::fixed(1));
        let blocks = kinds.iter().map(|(k, t)| m.new_block(BlockAttrs::new(*k), t)).collect();
        Document::from_blocks(blocks, IdGen::fixed(2)).unwrap()
    }

    #[test]
    fn lists_headings_that_have_text() {
        use BlockKind::{Heading as H, Paragraph as P};
        let mut d = doc(&[(BlockKind::Toc(Toc::default()), ""), (H(1), "一"), (H(2), "二"), (P, "本文"), (H(3), " "), (H(5), "深い"), (H(1), "式\u{FFFC}注\u{FFFC}")]);
        let id = d.blocks()[6].id.clone();
        let marks = [Mark::new(MarkKind::math("x^2", false), 1..2), Mark::new(MarkKind::footnote("文"), 3..4)];
        let b = Block::new(id, BlockAttrs::new(H(1)), &format!("式{OBJECT}注{OBJECT}")).with_marks(marks);
        let mut all = d.blocks().to_vec();
        all[6] = b;
        d = Document::from_blocks(all, IdGen::fixed(3)).unwrap();
        let show = |n| d.toc_lines(n).iter().map(|l| format!("{}{}{}", l.block, "-".repeat(l.level.into()), l.text)).collect::<Vec<_>>().join("/");
        assert_eq!(show(3), "1-一/2--二/5---深い/6-式x^2注");
        assert_eq!(show(2), "1-一/2--二/6-式x^2注");
        assert_eq!(show(1), "1-一/6-式x^2注");
        assert_eq!(d.toc(), Some((0, Toc::default())));
    }

    #[test]
    fn a_hidden_toc_passes_its_page_break_on() {
        let p = (BlockKind::Paragraph, "字");
        let toc = (BlockKind::Toc(Toc::default()), "");
        for (kinds, at, wide, sheet) in [(vec![p, toc, p], 1, vec![1], vec![2]), (vec![toc, p, p], 1, vec![1], vec![]), (vec![p, toc, p], 2, vec![2], vec![2])] {
            let mut d = doc(&kinds);
            let op = d.set_page_break_op(&d.blocks()[at].id.clone(), true).unwrap().unwrap();
            d.apply_op(&op).unwrap();
            let shown = |d: &Document| (0..3).filter(|i| d.page_break_shown(*i)).collect::<Vec<_>>();
            assert_eq!(shown(&d), wide);
            d.set_mode(Mode::Genko);
            assert_eq!(shown(&d), sheet);
        }
    }
}
