//! Source file identifiers, byte spans, and macro expansion traces.

use crate::index::Idx;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FileId(pub u32);

impl Idx for FileId {
    fn from_usize(idx: usize) -> Self {
        Self(idx as u32)
    }
    fn index(self) -> usize {
        self.0 as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ExpansionId(pub u32);

impl Idx for ExpansionId {
    fn from_usize(idx: usize) -> Self {
        Self(idx as u32)
    }
    fn index(self) -> usize {
        self.0 as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Span {
    pub file: FileId,
    pub start: u32,
    pub end: u32,
    pub expansion: Option<ExpansionId>,
}

impl Span {
    pub const fn new(file: FileId, start: u32, end: u32) -> Self {
        Self {
            file,
            start,
            end,
            expansion: None,
        }
    }

    pub const fn dummy() -> Self {
        Self::new(FileId(0), 0, 0)
    }

    pub fn merge(self, other: Self) -> Self {
        debug_assert_eq!(self.file, other.file);
        Self {
            file: self.file,
            start: self.start.min(other.start),
            end: self.end.max(other.end),
            expansion: self.expansion.or(other.expansion),
        }
    }
}
