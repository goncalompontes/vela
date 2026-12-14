//! Byte offsets, 1-based line/column positions, and UTF-16 offsets for browser
//! selections.

pub struct SourceLayout<'a> {
    src: &'a str,
    line_starts: Vec<usize>,
    utf16: Vec<u32>,
}

impl<'a> SourceLayout<'a> {
    pub fn new(src: &'a str) -> Self {
        let mut line_starts = vec![0];
        let mut utf16 = vec![0u32; src.len() + 1];
        let mut units = 0u32;
        for (byte, ch) in src.char_indices() {
            let end = byte + ch.len_utf8();
            for slot in &mut utf16[byte..end] {
                *slot = units;
            }
            if ch == '\n' {
                line_starts.push(end);
            }
            units += ch.len_utf16() as u32;
            utf16[end] = units;
        }
        Self {
            src,
            line_starts,
            utf16,
        }
    }

    pub fn utf16_offset(&self, byte: u32) -> u32 {
        let idx = (byte as usize).min(self.src.len());
        self.utf16.get(idx).copied().unwrap_or(0)
    }

    /// Returns `(line, column)`, both 1-based, for a byte offset.
    pub fn line_col(&self, byte: u32) -> (u32, u32) {
        let byte = (byte as usize).min(self.src.len());
        let line = self
            .line_starts
            .partition_point(|&start| start <= byte)
            .saturating_sub(1);
        let line_start = self.line_starts[line];
        let column = self.src[line_start..byte].chars().count() as u32 + 1;
        (line as u32 + 1, column)
    }

    /// Returns `(line, utf16_column)` 0-based for LSP positions.
    pub fn line_utf16(&self, byte: u32) -> (u32, u32) {
        let (line, _) = self.line_col(byte);
        let line_start = self.line_starts[(line - 1) as usize];
        let column = self.utf16_offset(byte) - self.utf16_offset(line_start as u32);
        (line - 1, column)
    }

    /// Converts a 0-based LSP position (line, UTF-16 column) to a byte offset.
    pub fn offset_utf16(&self, line: u32, character: u32) -> u32 {
        let Some(&start) = self.line_starts.get(line as usize) else {
            return self.src.len() as u32;
        };
        let end = self
            .line_starts
            .get(line as usize + 1)
            .copied()
            .unwrap_or(self.src.len());
        let mut byte = start;
        let mut units = 0u32;
        for ch in self.src[start..end].chars() {
            if units >= character || ch == '\n' {
                break;
            }
            units += ch.len_utf16() as u32;
            byte += ch.len_utf8();
        }
        byte as u32
    }

    /// Source text for a 1-based line, without its trailing newline.
    pub fn line_text(&self, line: u32) -> &'a str {
        let Some(&start) = self.line_starts.get(line.saturating_sub(1) as usize) else {
            return "";
        };
        let end = self
            .line_starts
            .get(line as usize)
            .copied()
            .unwrap_or(self.src.len());
        self.src[start..end].trim_end_matches(['\n', '\r'])
    }
}
