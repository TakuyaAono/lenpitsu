//! The document, and applying Ops and transactions.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::ops::Range;

use crate::block::{Block, BlockAttrs, BlockId, BlockKind, strip_newlines};
use crate::id::IdGen;
use crate::marks::{Mark, MarkKind};
use crate::op::{Op, Transaction};
use crate::text;

/// Layout mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Mode {
    /// Horizontal writing.
    #[default]
    Yokogaki,
    /// Manuscript paper (vertical writing).
    Genko,
}

/// Metadata of the document.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Metadata {
    pub title: String,
    /// The title follows the file name (the author has not set one).
    pub title_from_file: bool,
    pub author: String,
    /// Identifier of the document (`dc:identifier` of the EPUB, `urn:uuid:…`). Created at the first save.
    pub identifier: String,
    /// Language (BCP 47; the default is `ja`).
    pub language: String,
}

impl Metadata {
    /// The title and how it was set.
    pub fn title_state(&self) -> TitleState {
        TitleState { text: self.title.clone(), from_file: self.title_from_file }
    }
}

/// The title, and how it was set.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct TitleState {
    pub text: String,
    /// Follows the file name.
    pub from_file: bool,
}

impl TitleState {
    /// A title set by the author (or by an accepted AI proposal).
    pub fn authored(text: impl Into<String>) -> Self {
        Self { text: text.into(), from_file: false }
    }

    /// Whether it is the same title. While following the file name, it counts as the same even if the text
    /// changes with the save location.
    pub fn same(&self, other: &Self) -> bool {
        self.from_file == other.from_file && (self.from_file || self.text == other.text)
    }
}

/// Why an Op could not be applied. Whichever happens, the document does not change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelError {
    /// There is no such block.
    NoBlock(BlockId),
    /// A block with the same ID already exists.
    DuplicateId(BlockId),
    /// The position or range is outside the block.
    OutOfRange { block: BlockId, range: Range<usize> },
    /// What the Op assumes (the string to delete, marks, the preceding block, attributes) does not match the
    /// document.
    Mismatch(BlockId),
    /// The characters to insert or delete would join a neighboring character into one, so the position is
    /// undefined.
    GraphemeMerge(BlockId),
    /// An invalid value (heading level and so on).
    Invalid(String),
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ModelError::NoBlock(id) => write!(f, "ブロック {id} がない"),
            ModelError::DuplicateId(id) => write!(f, "ブロック {id} は既にある"),
            ModelError::OutOfRange { block, range } => {
                write!(f, "ブロック {block} の範囲外: {range:?}")
            }
            ModelError::Mismatch(id) => write!(f, "ブロック {id} の内容が操作の前提と合わない"),
            ModelError::GraphemeMerge(id) => {
                write!(f, "ブロック {id}: 前後の字とまとまってしまう文字は入れられない")
            }
            ModelError::Invalid(s) => write!(f, "不正な値: {s}"),
        }
    }
}

impl std::error::Error for ModelError {}

/// An applied transaction. Holds the inverse Ops, used for undo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    pub tx: Transaction,
    /// Inverse Ops (applying them in this order restores the document).
    pub inverse: Vec<Op>,
    /// Revision after applying.
    pub rev: u64,
}

/// How the fonts to put in the EPUB are decided.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FontEmbedding {
    /// In fixed documents, include the redistributable ones among the fonts in use (nothing with only the
    /// reflowable version).
    #[default]
    Auto,
    /// Include those in `embed_fonts`.
    Chosen,
    /// Include none.
    Never,
}

/// A document. Holds the sequence of blocks and the revision `rev`, which grows with every transaction.
///
/// Blocks are held in a flat sequence (each list item is a block, and nesting is expressed by the depth
/// attribute). Table cells are blocks in the flat sequence too, with their position held in the kind
/// ([`crate::Cell`]).
#[derive(Clone, Debug)]
pub struct Document {
    pub meta: Metadata,
    pub mode: Mode,
    /// Paper and margins of the author's layout version (for the current layout). `None` is the default of
    /// each layout.
    pub page: Option<crate::PageSetup>,
    /// Paper and margins of the other layout. Used when the layout is switched back ([`Document::set_mode`]).
    pub other_page: Option<crate::PageSetup>,
    /// Grid of the manuscript paper. `None` is the default (400 characters). Used only with manuscript paper.
    pub grid: Option<crate::GridSetup>,
    /// Character size and line spacing of the body text in the author's layout version. `None` is the default
    /// (10pt, 17.5pt). Used only for horizontal writing.
    pub body_text: Option<crate::BodyText>,
    /// Base fonts.
    pub fonts: crate::BaseFonts,
    /// The look (theme, colors, form of the headings). `None` is standard.
    pub look: Option<crate::Look>,
    /// How the fonts to put in the EPUB are decided.
    pub embedding: FontEmbedding,
    /// Fonts to put in the EPUB (family names). Only those the user chose (with [`FontEmbedding::Chosen`]).
    pub embed_fonts: Vec<String>,
    blocks: Vec<Block>,
    rev: u64,
    ids: IdGen,
    /// Per block, the revision in which its contents (characters, marks, attributes) last changed. 0 if not
    /// listed.
    changed: HashMap<BlockId, u64>,
}

impl Document {
    /// A document with a single empty paragraph.
    pub fn new() -> Self {
        Self::with_id_gen(IdGen::new())
    }

    /// Creates one with a given way of making IDs (tests use `IdGen::fixed`).
    pub fn with_id_gen(mut ids: IdGen) -> Self {
        let id = ids.next(BlockKind::Paragraph, |_| false);
        Self {
            meta: Metadata {
                language: "ja".into(),
                ..Default::default()
            },
            mode: Mode::default(),
            page: None,
            other_page: None,
            grid: None,
            body_text: None,
            fonts: Default::default(),
            look: None,
            embedding: FontEmbedding::default(),
            embed_fonts: Vec::new(),
            blocks: vec![Block::new(id, BlockAttrs::new(BlockKind::Paragraph), "")],
            rev: 0,
            ids,
            changed: HashMap::new(),
        }
    }

    /// Creates one from a sequence of blocks (for reading). If empty, one empty paragraph is added. Duplicate
    /// IDs are an error.
    pub fn from_blocks(blocks: Vec<Block>, ids: IdGen) -> Result<Self, ModelError> {
        let mut seen = HashSet::new();
        for b in &blocks {
            if !seen.insert(b.id.clone()) {
                return Err(ModelError::DuplicateId(b.id.clone()));
            }
            if !b.is_valid() {
                return Err(ModelError::Invalid(format!("{:?}", b.kind())));
            }
        }
        let mut d = Self::with_id_gen(ids);
        if !blocks.is_empty() {
            d.blocks = blocks;
        }
        Ok(d)
    }

    /// Paper and margins of the author's layout version (the default if not specified).
    pub fn page_setup(&self) -> crate::PageSetup {
        self.page.unwrap_or_else(|| crate::PageSetup::default_for(self.mode))
    }

    /// Paper and margins for `mode` (the default if not specified).
    pub fn page_for(&self, mode: Mode) -> crate::PageSetup {
        let p = if mode == self.mode { self.page } else { self.other_page };
        p.unwrap_or_else(|| crate::PageSetup::default_for(mode))
    }

    /// Changes the layout. Neither the text nor the settings are deleted, and the paper and margins become
    /// those last used with that layout.
    pub fn set_mode(&mut self, mode: Mode) {
        if mode != self.mode {
            self.mode = mode;
            std::mem::swap(&mut self.page, &mut self.other_page);
        }
    }

    /// Character settings of horizontal body text. `None` on manuscript paper, where the grid decides the
    /// text size.
    pub fn horizontal_text(&self) -> Option<crate::BodyText> {
        self.body_text.filter(|_| self.mode == Mode::Yokogaki)
    }

    /// Grid of the manuscript paper (the default if not specified).
    pub fn grid_setup(&self) -> crate::GridSetup {
        self.grid.unwrap_or_default()
    }

    pub fn rev(&self) -> u64 {
        self.rev
    }

    /// Makes this the document that takes the place of `old` (when going back to an earlier version). The
    /// revision number continues from `old`, and every paragraph counts as changed. The paragraph protection
    /// of `old` is kept.
    pub fn in_place_of(mut self, old: &Document) -> Self {
        self.rev = old.rev + 1;
        self.changed = self.blocks.iter().map(|b| (b.id.clone(), self.rev)).collect();
        let protected: HashSet<&BlockId> = old.blocks.iter().filter(|b| b.attrs.protected).map(|b| &b.id).collect();
        for b in &mut self.blocks {
            b.attrs.protected = protected.contains(&b.id);
        }
        self
    }

    /// The revision in which the contents of a block (characters, marks, attributes) last changed. If
    /// unchanged since it was created or read, the revision in which it was created (0 for those read). Used
    /// to judge whether an AI proposal is stale (changed after the revision that was read).
    pub fn changed_at(&self, id: &BlockId) -> u64 {
        self.changed.get(id).copied().unwrap_or(0)
    }

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// Number of footnotes before block `i`. The number of a footnote is this plus its order in the
    /// paragraph.
    pub fn footnotes_before(&self, i: usize) -> usize {
        self.blocks.iter().take(i).map(|b| b.footnotes().len()).sum()
    }

    pub fn block(&self, id: &BlockId) -> Option<&Block> {
        self.index_of(id).map(|i| &self.blocks[i])
    }

    pub fn index_of(&self, id: &BlockId) -> Option<usize> {
        self.blocks.iter().position(|b| &b.id == id)
    }

    /// Op that changes the title.
    pub fn set_title_op(&self, title: &str) -> Op {
        Op::SetTitle { before: self.meta.title_state(), after: TitleState::authored(title) }
    }

    /// A table number not in use yet.
    pub fn next_table(&self) -> u32 {
        self.blocks.iter().filter_map(|b| b.kind().cell()).map(|c| c.table + 1).max().unwrap_or(1)
    }

    /// A new block ID (unique within the document).
    pub fn new_id(&mut self, kind: BlockKind) -> BlockId {
        let blocks = &self.blocks;
        self.ids.next(kind, |id| blocks.iter().any(|b| &b.id == id))
    }

    /// A new block (with an ID assigned).
    pub fn new_block(&mut self, attrs: BlockAttrs, text: &str) -> Block {
        let id = self.new_id(attrs.kind);
        Block::new(id, attrs, text)
    }

    /// Turns the text into a flat string (one line per block; for checking and searching).
    pub fn plain_text(&self) -> String {
        let mut s = String::new();
        for (i, b) in self.blocks.iter().enumerate() {
            if i > 0 {
                s.push('\n');
            }
            s.push_str(b.text());
        }
        s
    }

    // ---- Make Ops (filling in what is deleted) ----

    /// Op that inserts characters. Line breaks are removed.
    pub fn insert_text_op(&self, block: &BlockId, at: usize, s: &str, marks: &[MarkKind]) -> Op {
        let text = strip_newlines(s);
        let n = text::grapheme_len(&text);
        // Characters inserted inside a furigana range belong to it (those inserted at its ends do not)
        let inside = self
            .block(block)
            .into_iter()
            .flat_map(|b| b.marks().iter())
            .filter(|m| matches!(m.kind, MarkKind::Ruby { .. }) && m.range.start < at && at < m.range.end)
            .map(|m| m.kind.clone());
        Op::InsertText {
            block: block.clone(),
            at,
            marks: marks.iter().cloned().chain(inside).map(|k| Mark::new(k, 0..n)).collect(),
            text,
        }
    }

    /// Op that deletes characters.
    pub fn delete_text_op(&self, block: &BlockId, range: Range<usize>) -> Result<Op, ModelError> {
        let b = self.get(block)?;
        let s = text::slice(b.text(), range.clone()).ok_or_else(|| ModelError::OutOfRange {
            block: block.clone(),
            range: range.clone(),
        })?;
        Ok(Op::DeleteText {
            block: block.clone(),
            text: s.to_string(),
            marks: b.marks().slice(range.clone()),
            range,
        })
    }

    /// Op that applies (`on`) or removes a mark on a range.
    pub fn set_mark_op(
        &self,
        block: &BlockId,
        range: Range<usize>,
        kind: MarkKind,
        on: bool,
    ) -> Result<Op, ModelError> {
        let b = self.get(block)?;
        if range.start > range.end || range.end > b.len() {
            return Err(ModelError::OutOfRange {
                block: block.clone(),
                range,
            });
        }
        let before = b.marks().ranges_of(&kind);
        let mut tmp = b.marks().clone();
        if on {
            let mut rs = before.clone();
            rs.push(range);
            tmp.set_ranges(&kind, &rs);
        } else {
            let mut rs = Vec::new();
            for r in &before {
                if r.start < range.start {
                    rs.push(r.start..r.end.min(range.start));
                }
                if r.end > range.end {
                    rs.push(r.start.max(range.end)..r.end);
                }
            }
            tmp.set_ranges(&kind, &rs);
        }
        Ok(Op::SetMarks {
            block: block.clone(),
            after: tmp.ranges_of(&kind),
            before,
            kind,
        })
    }

    /// Op that deletes a block.
    pub fn delete_block_op(&self, block: &BlockId) -> Result<Op, ModelError> {
        let i = self
            .index_of(block)
            .ok_or_else(|| ModelError::NoBlock(block.clone()))?;
        Ok(Op::DeleteBlock {
            after: i.checked_sub(1).map(|j| self.blocks[j].id.clone()),
            block: self.blocks[i].clone(),
        })
    }

    /// Op that moves a block (`to_after` is the preceding block in the sequence without the moved block).
    pub fn move_block_op(
        &self,
        block: &BlockId,
        to_after: Option<BlockId>,
    ) -> Result<Op, ModelError> {
        let i = self
            .index_of(block)
            .ok_or_else(|| ModelError::NoBlock(block.clone()))?;
        Ok(Op::MoveBlock {
            block: block.clone(),
            from_after: i.checked_sub(1).map(|j| self.blocks[j].id.clone()),
            to_after,
        })
    }

    /// Op that changes attributes.
    pub fn set_attrs_op(&self, block: &BlockId, after: BlockAttrs) -> Result<Op, ModelError> {
        let b = self.get(block)?;
        Ok(Op::SetAttrs {
            block: block.clone(),
            before: b.attrs.clone(),
            after,
        })
    }

    // ---- Apply ----

    /// Applies a transaction. If an Op fails midway, the Ops before it are reverted and an error is returned
    /// (the document does not change).
    pub fn apply(&mut self, tx: Transaction) -> Result<Applied, ModelError> {
        let mut inverse: Vec<Op> = Vec::with_capacity(tx.ops.len());
        for op in &tx.ops {
            match self.apply_op(op) {
                Ok(inv) => inverse.push(inv),
                Err(e) => {
                    for inv in inverse.iter().rev() {
                        self.apply_op(inv)
                            .expect("適用できた Op の逆 Op は必ず適用できる");
                    }
                    return Err(e);
                }
            }
        }
        inverse.reverse();
        let touched: Vec<BlockId> = tx
            .ops
            .iter()
            .filter(|op| !matches!(op, Op::MoveBlock { .. }))
            .filter_map(|op| op.block_id().cloned())
            .collect();
        for id in touched {
            self.changed.insert(id, self.rev + 1);
        }
        // Never leave the document empty (if the last block is deleted, add an empty paragraph)
        if self.blocks.is_empty() {
            let b = self.new_block(BlockAttrs::new(BlockKind::Paragraph), "");
            let op = Op::InsertBlock {
                after: None,
                block: b,
            };
            let inv = self.apply_op(&op).expect("空の文書への挿入");
            inverse.insert(0, inv);
            let mut tx = tx;
            tx.ops.push(op);
            self.rev += 1;
            return Ok(Applied {
                tx,
                inverse,
                rev: self.rev,
            });
        }
        self.rev += 1;
        Ok(Applied {
            tx,
            inverse,
            rev: self.rev,
        })
    }

    /// Applies one Op and returns the inverse Op. On failure, the document does not change.
    pub fn apply_op(&mut self, op: &Op) -> Result<Op, ModelError> {
        match op {
            Op::InsertText {
                block,
                at,
                text: s,
                marks,
            } => {
                let n = text::grapheme_len(s);
                if s.contains(['\n', '\r']) {
                    return Err(ModelError::Invalid("本文に改行は入れられない".into()));
                }
                if marks.iter().any(|m| m.range.start > m.range.end || m.range.end > n) {
                    return Err(ModelError::Invalid("装飾の範囲が入れる文字の外".into()));
                }
                let b = self.get_mut(block)?;
                if b.is_whole() {
                    return Err(ModelError::Invalid("画像と目次の段落に文字は入れられない".into()));
                }
                if *at > b.len() {
                    return Err(ModelError::OutOfRange {
                        block: block.clone(),
                        range: *at..*at,
                    });
                }
                b.insert(*at, s, marks)
                    .ok_or_else(|| ModelError::GraphemeMerge(block.clone()))?;
            }
            Op::DeleteText {
                block,
                range,
                text: s,
                marks,
            } => {
                let b = self.get_mut(block)?;
                let cur = text::slice(b.text(), range.clone()).ok_or_else(|| {
                    ModelError::OutOfRange {
                        block: block.clone(),
                        range: range.clone(),
                    }
                })?;
                if cur != s || crate::marks::MarkSet::from_marks(b.marks().slice(range.clone()))
                    != crate::marks::MarkSet::from_marks(marks.iter().cloned())
                {
                    return Err(ModelError::Mismatch(block.clone()));
                }
                b.remove(range.clone())
                    .ok_or_else(|| ModelError::GraphemeMerge(block.clone()))?;
            }
            Op::SetMarks {
                block,
                kind,
                before,
                after,
            } => {
                let b = self.get_mut(block)?;
                let len = b.len();
                if b.marks().ranges_of(kind) != *before {
                    return Err(ModelError::Mismatch(block.clone()));
                }
                if after.iter().any(|r| r.start > r.end || r.end > len) {
                    return Err(ModelError::OutOfRange {
                        block: block.clone(),
                        range: after.first().cloned().unwrap_or(0..0),
                    });
                }
                b.marks_mut().set_ranges(kind, after);
            }
            Op::InsertBlock { after, block } => {
                if self.index_of(&block.id).is_some() {
                    return Err(ModelError::DuplicateId(block.id.clone()));
                }
                if !block.is_valid() {
                    return Err(ModelError::Invalid(format!("{:?}", block.kind())));
                }
                if block.marks().max_end() > block.len() || !block.marks().is_normalized() {
                    return Err(ModelError::Invalid("装飾の範囲がブロックの外".into()));
                }
                let at = self.position_after(after)?;
                self.blocks.insert(at, block.clone());
            }
            Op::DeleteBlock { after, block } => {
                let i = self
                    .index_of(&block.id)
                    .ok_or_else(|| ModelError::NoBlock(block.id.clone()))?;
                if self.blocks[i] != *block || self.prev_id(i) != *after {
                    return Err(ModelError::Mismatch(block.id.clone()));
                }
                self.blocks.remove(i);
            }
            Op::MoveBlock {
                block,
                from_after,
                to_after,
            } => {
                let i = self
                    .index_of(block)
                    .ok_or_else(|| ModelError::NoBlock(block.clone()))?;
                if self.prev_id(i) != *from_after {
                    return Err(ModelError::Mismatch(block.clone()));
                }
                if to_after.as_ref() == Some(block) {
                    return Err(ModelError::Invalid("自分の後ろへは動かせない".into()));
                }
                let b = self.blocks.remove(i);
                match self.position_after(to_after) {
                    Ok(at) => self.blocks.insert(at, b),
                    Err(e) => {
                        self.blocks.insert(i, b);
                        return Err(e);
                    }
                }
            }
            Op::SetAttrs {
                block,
                before,
                after,
            } => {
                if !after.is_valid() {
                    return Err(ModelError::Invalid(format!("{:?}", after.kind)));
                }
                let b = self.get_mut(block)?;
                if b.attrs != *before {
                    return Err(ModelError::Mismatch(block.clone()));
                }
                if (after.picture.is_some() || after.kind.toc().is_some()) && !b.is_empty() {
                    return Err(ModelError::Invalid("文字のある段落は画像や目次にできない".into()));
                }
                b.attrs = after.clone();
            }
            Op::SetFonts { before, after } => {
                // As with the title, if it was changed in "Document settings" in between, keep that
                if self.fonts == *before {
                    self.fonts = after.clone();
                }
            }
            Op::SetLook { before, after } => {
                if self.look == *before {
                    self.look = after.clone();
                }
            }
            Op::SetBodyText { before, after } => {
                if self.body_text == *before {
                    self.body_text = *after;
                }
            }
            Op::SetTitle { before, after } => {
                if after.text.contains(['\n', '\r']) {
                    return Err(ModelError::Invalid("題名に改行は入れられない".into()));
                }
                // If the title was changed in "Document settings" in between, keep that (undo and redo do not
                // overwrite it)
                if self.meta.title_state().same(before) {
                    self.meta.title = after.text.clone();
                    self.meta.title_from_file = after.from_file;
                }
            }
        }
        Ok(op.inverse())
    }

    /// Checks the invariants (for tests): at least one block, unique IDs, marks normalized and within range.
    pub fn check_invariants(&self) -> Result<(), String> {
        if self.blocks.is_empty() {
            return Err("ブロックがない".into());
        }
        if self.blocks.iter().filter(|b| b.kind().toc().is_some()).count() > 1 {
            return Err("目次が 2 つ以上ある".into());
        }
        let mut seen = HashSet::new();
        for b in &self.blocks {
            if b.is_whole() && !b.is_empty() {
                return Err(format!("{}: 画像か目次に字がある", b.id));
            }
            if !seen.insert(&b.id) {
                return Err(format!("ID が重複: {}", b.id));
            }
            if !b.marks().is_normalized() {
                return Err(format!("{}: 装飾が正規化されていない", b.id));
            }
            if b.marks().max_end() > b.len() {
                return Err(format!("{}: 装飾が範囲外", b.id));
            }
            if b.text().contains(['\n', '\r']) {
                return Err(format!("{}: 本文に改行", b.id));
            }
        }
        Ok(())
    }

    fn get(&self, id: &BlockId) -> Result<&Block, ModelError> {
        self.block(id).ok_or_else(|| ModelError::NoBlock(id.clone()))
    }

    fn get_mut(&mut self, id: &BlockId) -> Result<&mut Block, ModelError> {
        let i = self
            .index_of(id)
            .ok_or_else(|| ModelError::NoBlock(id.clone()))?;
        Ok(&mut self.blocks[i])
    }

    fn prev_id(&self, i: usize) -> Option<BlockId> {
        i.checked_sub(1).map(|j| self.blocks[j].id.clone())
    }

    fn position_after(&self, after: &Option<BlockId>) -> Result<usize, ModelError> {
        match after {
            None => Ok(0),
            Some(id) => self
                .index_of(id)
                .map(|i| i + 1)
                .ok_or_else(|| ModelError::NoBlock(id.clone())),
        }
    }
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}
