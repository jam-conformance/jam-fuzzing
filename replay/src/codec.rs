//! The subset of the JAM codec that the traces, the fuzzer protocol and the report use.
//!
//! Fixed-width integers are little endian. A length prefix is a natural number in the
//! variable-length encoding of the Gray Paper. This is not the SCALE compact encoding.

use std::fmt;

/// A decoding error: the reason and the offset in the input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodeError {
    pub offset: usize,
    pub reason: &'static str,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at offset {}", self.reason, self.offset)
    }
}

impl std::error::Error for DecodeError {}

pub type Result<T> = std::result::Result<T, DecodeError>;

/// Reads values from a byte slice.
pub struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    /// The offset of the next byte.
    pub fn pos(&self) -> usize {
        self.pos
    }

    /// True when all bytes are read.
    pub fn is_empty(&self) -> bool {
        self.pos == self.data.len()
    }

    /// The bytes from `start` to the current offset.
    pub fn since(&self, start: usize) -> &'a [u8] {
        &self.data[start..self.pos]
    }

    /// An error at the current offset.
    pub fn error(&self, reason: &'static str) -> DecodeError {
        DecodeError {
            offset: self.pos,
            reason,
        }
    }

    pub fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        if len > self.data.len() - self.pos {
            return Err(self.error("not enough data"));
        }
        let data = &self.data[self.pos..self.pos + len];
        self.pos += len;
        Ok(data)
    }

    pub fn skip(&mut self, len: usize) -> Result<()> {
        self.take(len).map(|_| ())
    }

    pub fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        Ok(self.take(N)?.try_into().expect("slice has N bytes"))
    }

    pub fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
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

    pub fn f64(&mut self) -> Result<f64> {
        Ok(f64::from_le_bytes(self.array()?))
    }

    pub fn bool(&mut self) -> Result<bool> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(DecodeError {
                offset: self.pos - 1,
                reason: "invalid bool",
            }),
        }
    }

    /// Reads the discriminant of an option: true when a value follows.
    pub fn option(&mut self) -> Result<bool> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(DecodeError {
                offset: self.pos - 1,
                reason: "invalid option",
            }),
        }
    }

    /// Reads a natural number in the variable-length encoding of the Gray Paper. As jam-codec,
    /// refuses an encoding that is longer than necessary.
    pub fn natural(&mut self) -> Result<u64> {
        let start = self.pos;
        let first = self.u8()?;
        let len = first.leading_ones() as usize;
        let value = if len == 8 {
            self.u64()?
        } else {
            let mut value = 0u64;
            for (i, byte) in self.take(len)?.iter().enumerate() {
                value |= u64::from(*byte) << (8 * i);
            }
            let high = u64::from(first) & ((1u64 << (7 - len)) - 1);
            value | (high << (8 * len))
        };
        if natural_extra_bytes(value) != len {
            return Err(DecodeError {
                offset: start,
                reason: "non-canonical natural number",
            });
        }
        Ok(value)
    }

    /// Reads a length prefix. Each item of the sequence takes at least `min_item_len` bytes.
    pub fn length(&mut self, min_item_len: usize) -> Result<usize> {
        let start = self.pos;
        let len = self.natural()?;
        let available = (self.data.len() - self.pos) as u64;
        if len.saturating_mul(min_item_len.max(1) as u64) > available {
            return Err(DecodeError {
                offset: start,
                reason: "length prefix exceeds the input",
            });
        }
        Ok(len as usize)
    }

    /// Reads a byte sequence with a length prefix.
    pub fn bytes(&mut self) -> Result<&'a [u8]> {
        let len = self.length(1)?;
        self.take(len)
    }

    /// Reads a UTF-8 string with a length prefix.
    pub fn string(&mut self) -> Result<String> {
        let start = self.pos;
        String::from_utf8(self.bytes()?.to_vec()).map_err(|_| DecodeError {
            offset: start,
            reason: "invalid UTF-8",
        })
    }
}

/// The number of bytes after the first byte in the encoding of a natural number.
fn natural_extra_bytes(value: u64) -> usize {
    (0..8).find(|&l| value < 1 << (7 * (l + 1))).unwrap_or(8)
}

/// Writes values to a byte vector.
#[derive(Default)]
pub struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn into_inner(self) -> Vec<u8> {
        self.buf
    }

    pub fn raw(&mut self, data: &[u8]) {
        self.buf.extend_from_slice(data);
    }

    pub fn u8(&mut self, value: u8) {
        self.buf.push(value);
    }

    pub fn u32(&mut self, value: u32) {
        self.raw(&value.to_le_bytes());
    }

    pub fn u64(&mut self, value: u64) {
        self.raw(&value.to_le_bytes());
    }

    pub fn f64(&mut self, value: f64) {
        self.raw(&value.to_le_bytes());
    }

    pub fn bool(&mut self, value: bool) {
        self.u8(value as u8);
    }

    /// Writes a natural number in the variable-length encoding of the Gray Paper.
    pub fn natural(&mut self, value: u64) {
        let len = natural_extra_bytes(value);
        if len == 8 {
            self.u8(0xff);
            self.u64(value);
            return;
        }
        let prefix = (0xff00u16 >> len) as u8;
        self.u8(prefix | (value >> (8 * len)) as u8);
        self.raw(&value.to_le_bytes()[..len]);
    }

    /// Writes a byte sequence with a length prefix.
    pub fn bytes(&mut self, data: &[u8]) {
        self.natural(data.len() as u64);
        self.raw(data);
    }

    /// Writes a string with a length prefix.
    pub fn string(&mut self, value: &str) {
        self.bytes(value.as_bytes());
    }
}

/// Formats bytes as lowercase hex with a `0x` prefix, as jam-types-py does.
pub fn hex(data: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(2 + 2 * data.len());
    out.push_str("0x");
    for byte in data {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0xf) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(value: u64) -> Vec<u8> {
        let mut w = Writer::new();
        w.natural(value);
        w.into_inner()
    }

    #[test]
    fn natural_known_encodings() {
        assert_eq!(encode(0), [0x00]);
        assert_eq!(encode(127), [0x7f]);
        assert_eq!(encode(128), [0x80, 0x80]);
        // 305 key-values: the prefix of a state in a published trace.
        assert_eq!(encode(305), [0x81, 0x31]);
        assert_eq!(encode((1 << 14) - 1), [0xbf, 0xff]);
        assert_eq!(encode(1 << 14), [0xc0, 0x00, 0x40]);
        assert_eq!(
            encode((1 << 56) - 1),
            [0xfe, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]
        );
        assert_eq!(encode(1 << 56), [0xff, 0, 0, 0, 0, 0, 0, 0, 1]);
    }

    #[test]
    fn natural_round_trip() {
        let mut values = vec![0, 1, u64::MAX];
        for shift in 1..64 {
            let v = 1u64 << shift;
            values.extend([v - 1, v, v + 1]);
        }
        for value in values {
            let data = encode(value);
            let mut r = Reader::new(&data);
            assert_eq!(r.natural().unwrap(), value, "value {value}");
            assert!(r.is_empty(), "value {value}");
        }
    }

    #[test]
    fn natural_non_canonical() {
        // 3 needs no extra byte, 100 needs none, 1 << 14 needs two.
        for data in [&[0x80, 0x03][..], &[0x80, 0x64], &[0xe0, 0x00, 0x40, 0x00]] {
            assert!(Reader::new(data).natural().is_err(), "{data:02x?}");
        }
        // The 9-byte form is only for values of 2^56 or more.
        assert!(Reader::new(&[0xff, 1, 0, 0, 0, 0, 0, 0, 0])
            .natural()
            .is_err());
    }

    #[test]
    fn string_must_be_utf8() {
        assert_eq!(Reader::new(&[0x02, b'o', b'k']).string().unwrap(), "ok");
        let err = Reader::new(&[0x02, 0xff, 0xfe]).string().unwrap_err();
        assert_eq!(err.reason, "invalid UTF-8");
    }

    #[test]
    fn length_prefix_beyond_input() {
        let data = [0x05, 0x00];
        assert!(Reader::new(&data).length(1).is_err());
        assert_eq!(Reader::new(&data[..1]).length(1).ok(), None);
        assert_eq!(Reader::new(&[0x01, 0xaa]).bytes().unwrap(), [0xaa]);
    }

    #[test]
    fn hex_format() {
        assert_eq!(hex(&[]), "0x");
        assert_eq!(hex(&[0x00, 0xab, 0x0f]), "0x00ab0f");
    }
}
