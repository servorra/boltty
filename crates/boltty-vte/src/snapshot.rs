// Modified by the Boltty project; see FORK.md in this crate.
//! A small binary format for saving parser and terminal state and reading it back.
//!
//! Boltty's session server hands its terminals to a newer build of itself without ending the programs in them.
//! The old build writes everything it holds with a [`Writer`]; the new build reads it with a [`Reader`]. The
//! format has no schema of its own: each type writes its fields in a fixed order and reads them back in that
//! order, and the caller puts a version number in front of the whole. Integers are little endian, lengths are
//! `u64`, and every read is checked, so a short or damaged input gives an [`Error`], never a panic.

use std::fmt;

/// Why saved state could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// The result of reading saved state.
pub type Result<T> = std::result::Result<T, Error>;

/// Builds an [`Error`] from a description of what was wrong.
pub fn error(message: impl Into<String>) -> Error {
    Error(message.into())
}

/// Collects saved state into a byte buffer.
#[derive(Debug, Default)]
pub struct Writer {
    bytes: Vec<u8>,
}

impl Writer {
    pub fn new() -> Self {
        Self::default()
    }

    /// The bytes written so far.
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn u8(&mut self, value: u8) {
        self.bytes.push(value);
    }

    pub fn bool(&mut self, value: bool) {
        self.u8(u8::from(value));
    }

    pub fn u16(&mut self, value: u16) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub fn u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub fn u64(&mut self, value: u64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub fn i32(&mut self, value: i32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub fn i64(&mut self, value: i64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub fn usize(&mut self, value: usize) {
        self.u64(value as u64);
    }

    pub fn char(&mut self, value: char) {
        self.u32(u32::from(value));
    }

    /// A length followed by the bytes themselves.
    pub fn bytes(&mut self, value: &[u8]) {
        self.usize(value.len());
        self.bytes.extend_from_slice(value);
    }

    pub fn str(&mut self, value: &str) {
        self.bytes(value.as_bytes());
    }

    /// A presence byte, then the value when there is one.
    pub fn option<T>(&mut self, value: Option<T>, write: impl FnOnce(&mut Self, T)) {
        match value {
            Some(value) => {
                self.u8(1);
                write(self, value);
            },
            None => self.u8(0),
        }
    }

    /// A count, then each item.
    pub fn seq<T>(&mut self, items: impl ExactSizeIterator<Item = T>, mut write: impl FnMut(&mut Self, T)) {
        self.usize(items.len());
        for item in items {
            write(self, item);
        }
    }
}

/// Reads saved state back, checking every length against what is left.
#[derive(Debug)]
pub struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    /// Bytes not read yet.
    pub fn remaining(&self) -> usize {
        self.bytes.len() - self.at
    }

    /// Fails unless every byte was read, so trailing data is never ignored silently.
    pub fn finish(&self) -> Result<()> {
        match self.remaining() {
            0 => Ok(()),
            left => Err(error(format!("{left} bytes left over"))),
        }
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        if count > self.remaining() {
            return Err(error(format!("ends early: {count} bytes wanted, {} left", self.remaining())));
        }
        let slice = &self.bytes[self.at..self.at + count];
        self.at += count;
        Ok(slice)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut out = [0; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    pub fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    pub fn bool(&mut self) -> Result<bool> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(error(format!("{other} is not a boolean"))),
        }
    }

    pub fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    pub fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    pub fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    pub fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.array()?))
    }

    pub fn i64(&mut self) -> Result<i64> {
        Ok(i64::from_le_bytes(self.array()?))
    }

    pub fn usize(&mut self) -> Result<usize> {
        let value = self.u64()?;
        usize::try_from(value).map_err(|_| error(format!("{value} does not fit in usize")))
    }

    /// A `usize` that must be at most `max`, named in the error.
    pub fn usize_max(&mut self, max: usize, what: &str) -> Result<usize> {
        let value = self.usize()?;
        if value > max {
            return Err(error(format!("{what} is {value}, more than {max}")));
        }
        Ok(value)
    }

    pub fn char(&mut self) -> Result<char> {
        let value = self.u32()?;
        char::from_u32(value).ok_or_else(|| error(format!("{value:#x} is not a character")))
    }

    /// A length, then that many bytes. The length is checked against what is left before anything is allocated.
    pub fn bytes(&mut self) -> Result<&'a [u8]> {
        let len = self.usize()?;
        self.take(len)
    }

    pub fn string(&mut self) -> Result<String> {
        let bytes = self.bytes()?;
        String::from_utf8(bytes.to_vec()).map_err(|_| error("a string is not UTF-8"))
    }

    pub fn option<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T>) -> Result<Option<T>> {
        match self.u8()? {
            0 => Ok(None),
            1 => read(self).map(Some),
            other => Err(error(format!("{other} is not an option tag"))),
        }
    }

    /// A count, then each item. Each item takes at least `min_item` bytes (1 when unknown), so a count larger
    /// than the input could hold is refused before anything is allocated.
    pub fn seq<T>(&mut self, min_item: usize, mut read: impl FnMut(&mut Self) -> Result<T>) -> Result<Vec<T>> {
        let count = self.usize()?;
        if count.saturating_mul(min_item.max(1)) > self.remaining() {
            return Err(error(format!("{count} items cannot fit in {} bytes", self.remaining())));
        }
        let mut items = Vec::with_capacity(count);
        for _ in 0..count {
            items.push(read(self)?);
        }
        Ok(items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_read_back_in_order() {
        let mut w = Writer::new();
        w.u8(7);
        w.bool(true);
        w.u16(0xBEEF);
        w.u32(0xDEAD_BEEF);
        w.u64(u64::MAX - 1);
        w.i32(-5);
        w.i64(i64::MIN);
        w.char('é');
        w.str("héllo");
        w.option(Some(9u16), |w, v| w.u16(v));
        w.option(None::<u16>, |w, v| w.u16(v));
        w.seq([1u32, 2, 3].into_iter(), |w, v| w.u32(v));
        let bytes = w.into_bytes();

        let mut r = Reader::new(&bytes);
        assert_eq!(r.u8(), Ok(7));
        assert_eq!(r.bool(), Ok(true));
        assert_eq!(r.u16(), Ok(0xBEEF));
        assert_eq!(r.u32(), Ok(0xDEAD_BEEF));
        assert_eq!(r.u64(), Ok(u64::MAX - 1));
        assert_eq!(r.i32(), Ok(-5));
        assert_eq!(r.i64(), Ok(i64::MIN));
        assert_eq!(r.char(), Ok('é'));
        assert_eq!(r.string().as_deref(), Ok("héllo"));
        assert_eq!(r.option(Reader::u16), Ok(Some(9)));
        assert_eq!(r.option(Reader::u16), Ok(None));
        assert_eq!(r.seq(4, Reader::u32), Ok(vec![1, 2, 3]));
        assert_eq!(r.finish(), Ok(()));
    }

    #[test]
    fn damaged_input_is_an_error() {
        assert_eq!(Reader::new(&[1, 2]).u32(), Err(error("ends early: 4 bytes wanted, 2 left")));
        assert_eq!(Reader::new(&[2]).bool(), Err(error("2 is not a boolean")));
        // A length far past the end is refused before anything is allocated.
        let mut w = Writer::new();
        w.u64(u64::MAX / 2);
        let bytes = w.into_bytes();
        assert!(Reader::new(&bytes).bytes().is_err());
        assert!(Reader::new(&bytes).seq(1, Reader::u8).is_err());
        assert_eq!(Reader::new(&[0]).finish(), Err(error("1 bytes left over")));
    }
}
