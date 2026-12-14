//! Comment scanning that skips string/char literals and handles nested block
//! comments.

pub(super) fn scan(src: &str) -> Vec<(u32, u32)> {
    let mut scanner = CommentScanner {
        bytes: src.as_bytes(),
        pos: 0,
        comments: Vec::new(),
    };
    scanner.run();
    scanner.comments
}

struct CommentScanner<'a> {
    bytes: &'a [u8],
    pos: usize,
    comments: Vec<(u32, u32)>,
}

impl CommentScanner<'_> {
    fn run(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b'"' | b'\'' => {
                    let quote = self.bytes[self.pos];
                    self.pos = self.skip_quoted(self.pos + 1, quote);
                }
                b'/' if self.starts_with(b"//") => self.scan_line_comment(),
                b'/' if self.starts_with(b"/*") => self.scan_block_comment(),
                _ => self.pos += 1,
            }
        }
    }

    fn skip_quoted(&self, mut pos: usize, quote: u8) -> usize {
        while pos < self.bytes.len() {
            if self.bytes[pos] == b'\\' {
                pos += 2;
            } else if self.bytes[pos] == quote {
                return pos + 1;
            } else {
                pos += 1;
            }
        }
        pos
    }

    fn scan_line_comment(&mut self) {
        let start = self.pos;
        self.pos += 2;
        while self.pos < self.bytes.len() && self.bytes[self.pos] != b'\n' {
            self.pos += 1;
        }
        self.comments.push((start as u32, self.pos as u32));
    }

    fn scan_block_comment(&mut self) {
        let start = self.pos;
        self.pos += 2;
        let mut depth = 1usize;
        while self.pos < self.bytes.len() && depth > 0 {
            if self.starts_with(b"/*") {
                depth += 1;
                self.pos += 2;
            } else if self.starts_with(b"*/") {
                depth -= 1;
                self.pos += 2;
            } else {
                self.pos += 1;
            }
        }
        self.comments.push((start as u32, self.pos as u32));
    }

    fn starts_with(&self, needle: &[u8]) -> bool {
        self.bytes[self.pos..].starts_with(needle)
    }
}
