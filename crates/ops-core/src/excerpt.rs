//! Keeps what a command printed, for the user to read.

use std::collections::VecDeque;

/// Keeps the start and the end of an output, whatever its size.
pub(crate) struct Excerpt {
    /// How many bytes are kept at each end.
    kept: (usize, usize),
    head: Vec<u8>,
    tail: VecDeque<u8>,
    dropped: usize,
}

impl Excerpt {
    pub fn new(head: usize, tail: usize) -> Self {
        Self {
            kept: (head, tail),
            head: Vec::new(),
            tail: VecDeque::new(),
            dropped: 0,
        }
    }

    /// Whether something was left out.
    pub fn is_cut(&self) -> bool {
        self.dropped > 0
    }

    pub fn push(&mut self, bytes: &[u8]) {
        let room = self.kept.0.saturating_sub(self.head.len()).min(bytes.len());
        let (head, tail) = bytes.split_at(room);
        self.head.extend_from_slice(head);
        self.tail.extend(tail);
        let excess = self.tail.len().saturating_sub(self.kept.1);
        self.tail.drain(..excess);
        self.dropped += excess;
    }

    pub fn finish(self) -> String {
        let tail = Vec::from(self.tail);
        if self.dropped == 0 {
            return plain(&[self.head, tail].concat()).trim_end().to_owned();
        }
        let (head, tail) = (plain(&self.head), plain(&tail));
        format!(
            "{head}\n[{} bytes left out]\n{}",
            self.dropped,
            tail.trim_end()
        )
    }
}

/// Text without terminal sequences, nor characters that do not show: the user
/// has to see everything that is sent.
fn plain(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes).replace("\r\n", "\n");
    let mut clean = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => match chars.next() {
                Some('[') => {
                    chars.find(|c| ('@'..='~').contains(c));
                }
                Some(']') => {
                    while let Some(c) = chars.next() {
                        if c == '\x07' || (c == '\x1b' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                _ => {}
            },
            // Progress bars draw over the same line.
            '\r' => clean.push('\n'),
            '\n' | '\t' => clean.push(c),
            c if c.is_control() || is_invisible(c) => {}
            c => clean.push(c),
        }
    }
    clean
}

fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
        | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_is_cut_in_the_middle() {
        let mut excerpt = Excerpt::new(1000, 3000);
        excerpt.push(b"start ");
        for _ in 0..10 {
            excerpt.push(&[b'x'; 10_000]);
        }
        excerpt.push(b" end");
        let output = excerpt.finish();
        assert!(output.starts_with("start x") && output.ends_with("x end"));
        assert!(output.contains("bytes left out"));
        assert!(output.len() < 4100);
    }

    #[test]
    fn output_shows_everything_it_holds() {
        for (raw, expected) in [
            ("\x1b[32m200\x1b[0m GET\r\n", "200 GET\n"),
            ("\x1b]0;title\x07a\x1b]8;;x\x1b\\b", "ab"),
            ("10%\r20%", "10%\n20%"),
            ("a\u{200b}b\u{202e}c\u{e0041}\0", "abc"),
            ("é\tà", "é\tà"),
        ] {
            assert_eq!(plain(raw.as_bytes()), expected);
        }
    }
}
