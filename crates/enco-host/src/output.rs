//! The output of a process, read as text while it comes.
//!
//! The text never shows a secret the process was given and never breaks off inside a character, so
//! it can be shown or written down at any time.
use std::io;
use tokio::io::{AsyncRead, AsyncReadExt};

/// A secret value a process was given, and the text that is shown for it.
pub(crate) struct Masked {
    pub value: Vec<u8>,
    pub shown: String,
}

/// Turns one stream of a process's output into text as its bytes come.
///
/// A secret value is replaced where the output has it as the process was given it; output that
/// encodes the value, or splits it, is beyond this. Where values overlap, the longest is replaced.
/// Bytes that are no UTF-8 become the replacement character.
pub(crate) struct TextStream {
    /// The longest value first.
    masked: Vec<Masked>,
    /// Bytes that may begin a secret value; more of them will tell.
    unmatched: Vec<u8>,
    /// Bytes that begin a character; the rest of it is still to come.
    undecoded: Vec<u8>,
}

/// What stands at one place in the output.
enum Found<'m> {
    /// A byte that belongs to no secret value.
    Byte(u8),
    /// This secret value.
    Value(&'m Masked),
    /// What may be a secret value; only the bytes still to come can tell.
    Unsure,
}

impl TextStream {
    pub fn new(mut masked: Vec<Masked>) -> Self {
        masked.sort_by_key(|masked| std::cmp::Reverse(masked.value.len()));
        Self {
            masked,
            unmatched: Vec::new(),
            undecoded: Vec::new(),
        }
    }

    /// Take the next `bytes` of the stream, and return the text that can be shown now.
    ///
    /// Only bytes that may begin a secret value or a character wait for more, so a line shows as
    /// soon as it was written.
    pub fn push(&mut self, bytes: &[u8]) -> String {
        self.unmatched.extend_from_slice(bytes);
        self.text(true)
    }

    /// No more bytes come: return the text of those that waited for more.
    pub fn finish(&mut self) -> String {
        self.text(false)
    }

    fn text(&mut self, more_may_come: bool) -> String {
        let mut undecoded = std::mem::take(&mut self.undecoded);
        let mut at = 0;
        while let Some(found) = self.found(at, more_may_come) {
            match found {
                Found::Byte(byte) => {
                    undecoded.push(byte);
                    at += 1;
                }
                Found::Value(masked) => {
                    undecoded.extend_from_slice(masked.shown.as_bytes());
                    at += masked.value.len();
                }
                Found::Unsure => break,
            }
        }
        self.unmatched.drain(..at);
        self.undecoded = undecoded;
        self.decode(more_may_come)
    }

    /// What stands at `at` in the unmatched bytes; none at their end.
    fn found(&self, at: usize, more_may_come: bool) -> Option<Found<'_>> {
        let rest = &self.unmatched[at..];
        let &byte = rest.first()?;
        for masked in &self.masked {
            if rest.starts_with(&masked.value) {
                return Some(Found::Value(masked));
            }
            if more_may_come && masked.value.starts_with(rest) {
                return Some(Found::Unsure);
            }
        }
        Some(Found::Byte(byte))
    }

    fn decode(&mut self, more_may_come: bool) -> String {
        let mut text = String::new();
        let mut decoded = 0;
        for chunk in self.undecoded.utf8_chunks() {
            text.push_str(chunk.valid());
            decoded += chunk.valid().len();
            let invalid = chunk.invalid();
            let is_last = decoded + invalid.len() == self.undecoded.len();
            if more_may_come && is_last && begins_a_character(invalid) {
                break;
            }
            if !invalid.is_empty() {
                text.push(char::REPLACEMENT_CHARACTER);
            }
            decoded += invalid.len();
        }
        self.undecoded.drain(..decoded);
        text
    }
}

/// Whether more bytes after `bytes`, which are no UTF-8, could make them a character.
fn begins_a_character(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes).is_err_and(|error| error.error_len().is_none())
}

/// One pipe a process writes its output to, read as text.
pub(crate) struct OutputPipe<R> {
    /// Absent once nothing more is read from it.
    pipe: Option<R>,
    text: TextStream,
}

impl<R: AsyncRead + Unpin> OutputPipe<R> {
    pub fn new(pipe: R, text: TextStream) -> Self {
        Self {
            pipe: Some(pipe),
            text,
        }
    }

    /// Whether more text may come.
    pub fn is_open(&self) -> bool {
        self.pipe.is_some()
    }

    /// Wait for the next text, which is empty when what came cannot be shown yet. The pipe closes
    /// once no process has its other end open.
    ///
    /// Dropping the future loses nothing.
    pub async fn read(&mut self) -> io::Result<String> {
        let Some(pipe) = &mut self.pipe else {
            return Ok(String::new());
        };
        let mut buffer = [0; 8192];
        Ok(match pipe.read(&mut buffer).await? {
            0 => self.close(),
            read => self.text.push(&buffer[..read]),
        })
    }

    /// Read no more, even if a process still has the other end open. Returns the text that waited
    /// for more.
    pub fn close(&mut self) -> String {
        self.pipe = None;
        self.text.finish()
    }

    /// Read all the text there is, until no process has the other end open.
    pub async fn read_to_end(mut self) -> io::Result<String> {
        let mut text = String::new();
        while self.is_open() {
            text.push_str(&self.read().await?);
        }
        Ok(text)
    }
}

/// A text that grows bit by bit. A short one is kept whole; of a long one only the beginning and the
/// end are kept.
pub(crate) struct BothEnds {
    first: String,
    last: LastPart,
    limit: usize,
    /// How long the text is, with what was not kept.
    length: usize,
}

impl BothEnds {
    /// An empty text. Up to `limit` bytes of it are kept at each end.
    pub fn new(limit: usize) -> Self {
        Self {
            first: String::new(),
            last: LastPart::new(limit),
            limit,
            length: 0,
        }
    }

    pub fn push(&mut self, text: &str) {
        self.length += text.len();
        // Once some of the text is in the last part, all that follows goes there too.
        let room = match self.last.text() {
            "" => self.limit - self.first.len(),
            _ => 0,
        };
        let (first, rest) = text.split_at(text.floor_char_boundary(room));
        self.first.push_str(first);
        self.last.push(rest);
    }

    /// The text. Where some of it was not kept, it says how much.
    pub fn into_text(self) -> String {
        let (mut text, last) = (self.first, self.last.text());
        let left_out = self.length - text.len() - last.len();
        if left_out > 0 {
            text.push_str(&format!(
                "\n[truncated: {left_out} bytes are left out here]\n"
            ));
        }
        text.push_str(last);
        text
    }
}

/// The last part of a text that grows bit by bit.
pub(crate) struct LastPart {
    /// Cut back only once it is twice as long as the limit, so that each addition costs little.
    text: String,
    limit: usize,
}

impl LastPart {
    pub fn new(limit: usize) -> Self {
        Self {
            text: String::new(),
            limit,
        }
    }

    pub fn push(&mut self, text: &str) {
        self.text.push_str(text);
        if self.text.len() > 2 * self.limit {
            self.text.drain(..self.start());
        }
    }

    pub fn text(&self) -> &str {
        &self.text[self.start()..]
    }

    fn start(&self) -> usize {
        let over = self.text.len().saturating_sub(self.limit);
        self.text.ceil_char_boundary(over)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(secrets: &[(&str, &str)]) -> TextStream {
        let masked = |(value, name): &(&str, &str)| Masked {
            value: value.as_bytes().into(),
            shown: format!("[{name}]"),
        };
        TextStream::new(secrets.iter().map(masked).collect())
    }

    /// What `stream` makes of `bytes` that come in two parts, the first `cut` bytes long.
    fn in_two(mut stream: TextStream, bytes: &[u8], cut: usize) -> String {
        let (first, second) = bytes.split_at(cut);
        [stream.push(first), stream.push(second), stream.finish()].concat()
    }

    #[test]
    fn a_secret_never_shows_and_the_text_is_the_same_wherever_the_output_is_cut() {
        let secrets = [("abc", "short"), ("abcdef", "long"), ("密钥", "wide")];
        let output = "abcdef abc abcde xyz é密钥 密 ab".as_bytes();
        let shown = "[long] [short] [short]de xyz é[wide] 密 ab";
        for cut in 0..=output.len() {
            assert_eq!(in_two(stream(&secrets), output, cut), shown, "at {cut}");
        }
    }

    #[test]
    fn bytes_that_are_no_text_are_replaced_as_when_all_is_read_at_once() {
        // A stray byte, a character that breaks off for another, and one that the end cuts.
        let output = b"a\xffb\xe5\xaf\xe5\xaf\x86c\xf0\x9f\xa6";
        for cut in 0..=output.len() {
            let shown = String::from_utf8_lossy(output);
            assert_eq!(in_two(stream(&[]), output, cut), shown, "at {cut}");
        }
    }

    #[test]
    fn a_line_shows_at_once_and_only_what_may_be_a_secret_waits() {
        let mut stream = stream(&[("abcdef", "secret")]);
        assert_eq!(stream.push(b"Listening on 3000\n"), "Listening on 3000\n");
        assert_eq!(stream.push(b"token abc"), "token ");
        assert_eq!(stream.push(b"\n"), "abc\n");
    }

    #[test]
    fn the_ends_of_a_text_are_whole_characters_within_their_limit() {
        let mut last = LastPart::new(4);
        for (text, shown) in [
            ("a密", "a密"),
            ("钥", "钥"),
            ("bc", "bc"),
            ("defgh", "efgh"),
        ] {
            last.push(text);
            assert_eq!(last.text(), shown);
        }

        // However it comes, all of it is there until more than both ends has come.
        let shown = |parts: &[&str]| {
            let mut ends = BothEnds::new(4);
            parts.iter().for_each(|part| ends.push(part));
            ends.into_text()
        };
        assert_eq!(shown(&["ab", "cde", "密"]), "abcde密");
        assert_eq!(shown(&["abcde密"]), "abcde密");
        // Then a line between the two says how many bytes are left out.
        for parts in [&["ab", "密", "cd", "钥f"][..], &["ab密cd钥f"]] {
            let long = shown(parts);
            let lines: Vec<_> = long.lines().collect();
            assert!(matches!(lines[..], ["ab", left_out, "钥f"] if left_out.contains('5')));
        }
    }
}
