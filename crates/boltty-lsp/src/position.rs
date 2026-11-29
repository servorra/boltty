//! Byte offsets in the client's text to LSP positions and back, in the encoding the server chose.
//!
//! Lines end at LF, so a CRLF ends one line (its CR is the line's last unit). A position past the end of its line is
//! the line's end, and a line past the text's end is the text's end, as LSP asks.

/// The position encoding the server agreed to: UTF-8 when it offers it, else UTF-16, LSP's default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf16,
}

/// The LSP (line, character) of byte `offset` in `text`; an offset inside a character counts from its start.
pub fn to_lsp(text: &str, offset: usize, encoding: Encoding) -> (u32, u32) {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    let before = &text[..offset];
    let line = before.bytes().filter(|&b| b == b'\n').count();
    let start = before.rfind('\n').map_or(0, |at| at + 1);
    let column = &text[start..offset];
    let character = match encoding {
        Encoding::Utf8 => column.len(),
        Encoding::Utf16 if crate::faults::planted("lsp-bytes-as-utf16") => column.len(),
        Encoding::Utf16 => column.chars().map(char::len_utf16).sum(),
    };
    (to_u32(line), to_u32(character))
}

/// The byte offset in `text` of an LSP position.
pub fn from_lsp(text: &str, line: u32, character: u32, encoding: Encoding) -> usize {
    let mut start = 0;
    for _ in 0..line {
        match text[start..].find('\n') {
            Some(at) => start += at + 1,
            None => return text.len(),
        }
    }
    let end = text[start..].find('\n').map_or(text.len(), |at| start + at);
    let want = character as usize;
    let mut units = 0;
    for (index, ch) in text[start..end].char_indices() {
        if units >= want {
            return start + index;
        }
        units += match encoding {
            Encoding::Utf8 => ch.len_utf8(),
            Encoding::Utf16 => ch.len_utf16(),
        };
    }
    end
}

fn to_u32(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_characters_count_by_encoding() {
        let text = "\"é😀x\n";
        assert_eq!(to_lsp(text, 7, Encoding::Utf16), (0, 4));
        assert_eq!(to_lsp(text, 7, Encoding::Utf8), (0, 7));
        assert_eq!(from_lsp(text, 0, 4, Encoding::Utf16), 7);
        assert_eq!(from_lsp(text, 0, 7, Encoding::Utf8), 7);
        assert_eq!(from_lsp("a\r\nbc", 1, 1, Encoding::Utf8), 4);
        assert_eq!(from_lsp("a\nb", 5, 0, Encoding::Utf8), 3);
    }
}
