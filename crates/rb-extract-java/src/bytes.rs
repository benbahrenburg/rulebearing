//! A bounds-checked big-endian byte reader: every read returns an error naming the structure it
//! was reading, never a panic.
//!
//! - Architecture: [Security posture](../../../docs/architecture.md#security-posture) (untrusted
//!   input produces exit 2 with a named reason)
//! - Decision: [ADR-0042](../../../docs/adr/0042-the-java-class-file-reader-is-hand-written.md)
//! - Requirement: [NFR-SEC-01](../../../docs/prd.md#nfr-sec-01)

/// A structure that could not be read, and where.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("malformed {what} at offset {offset:#x}")]
pub struct ReadError {
    /// What was being read, for example `constant pool`.
    pub what: &'static str,
    /// The byte offset where reading failed.
    pub offset: usize,
}

/// The result of a read.
pub type Read<T> = Result<T, ReadError>;

/// A cursor over a byte slice. Offsets in its errors are relative to the whole file, whatever
/// part of it the cursor covers.
#[derive(Debug, Clone)]
pub struct Reader<'a> {
    data: &'a [u8],
    position: usize,
    base: usize,
    what: &'static str,
}

impl<'a> Reader<'a> {
    /// A reader over a whole file, reporting failures as `what`.
    pub fn new(data: &'a [u8], what: &'static str) -> Self {
        Self {
            data,
            position: 0,
            base: 0,
            what,
        }
    }

    /// The offset in the slice this cursor covers.
    pub fn position(&self) -> usize {
        self.position
    }

    /// Whether everything was read.
    pub fn is_done(&self) -> bool {
        self.position >= self.data.len()
    }

    /// Reports later failures as `what`.
    pub fn reading(&mut self, what: &'static str) {
        self.what = what;
    }

    /// The error for the current position.
    pub fn error(&self) -> ReadError {
        ReadError {
            what: self.what,
            offset: self.base.saturating_add(self.position),
        }
    }

    /// The next `length` bytes.
    ///
    /// # Errors
    /// When fewer remain.
    pub fn bytes(&mut self, length: usize) -> Read<&'a [u8]> {
        let slice = self
            .position
            .checked_add(length)
            .and_then(|end| self.data.get(self.position..end))
            .ok_or_else(|| self.error())?;
        self.position += length;
        Ok(slice)
    }

    /// A cursor over the next `length` bytes, which this one moves past.
    ///
    /// # Errors
    /// When fewer remain.
    pub fn part(&mut self, length: usize, what: &'static str) -> Read<Self> {
        let base = self.base.saturating_add(self.position);
        let data = self.bytes(length)?;
        Ok(Self {
            data,
            position: 0,
            base,
            what,
        })
    }

    /// One byte.
    ///
    /// # Errors
    /// At the end of the data.
    pub fn u8(&mut self) -> Read<u8> {
        Ok(self.bytes(1)?[0])
    }

    /// A `u16`.
    ///
    /// # Errors
    /// When fewer than two bytes remain.
    pub fn u16(&mut self) -> Read<u16> {
        let b = self.bytes(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }

    /// A `u32`.
    ///
    /// # Errors
    /// When fewer than four bytes remain.
    pub fn u32(&mut self) -> Read<u32> {
        let b = self.bytes(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// A `u64`.
    ///
    /// # Errors
    /// When fewer than eight bytes remain.
    pub fn u64(&mut self) -> Read<u64> {
        Ok(u64::from(self.u32()?) << 32 | u64::from(self.u32()?))
    }

    /// A `u32` length as a `usize`.
    ///
    /// # Errors
    /// When fewer than four bytes remain, or the length does not fit.
    pub fn length(&mut self) -> Read<usize> {
        let value = self.u32()?;
        usize::try_from(value).map_err(|_| self.error())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_big_endian() {
        let data = [
            1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 0, 0, 0, 3,
        ];
        let mut r = Reader::new(&data, "test");
        assert_eq!(r.u8(), Ok(1));
        assert_eq!(r.u16(), Ok(0x0203));
        assert_eq!(r.u32(), Ok(0x0405_0607));
        assert_eq!(r.u64(), Ok(0x0809_0A0B_0C0D_0E0F));
        assert!(!r.is_done());
        assert_eq!(r.length(), Ok(3));
        assert!(r.is_done());
        assert_eq!(r.position(), 19);
    }

    #[test]
    fn a_short_read_names_the_structure_and_the_offset_in_the_file() {
        let data = [0u8; 6];
        let mut r = Reader::new(&data, "whole");
        assert!(r.bytes(2).is_ok());
        let mut part = r
            .part(3, "part")
            .unwrap_or_else(|_| Reader::new(&[], "none"));
        assert_eq!(r.position(), 5);
        assert!(part.u16().is_ok());
        let error = part.u16().err();
        assert_eq!(
            error.map(|e| e.to_string()),
            Some("malformed part at offset 0x4".to_owned())
        );
        r.reading("tail");
        assert_eq!(
            r.u32(),
            Err(ReadError {
                what: "tail",
                offset: 5
            })
        );
        assert!(r.bytes(usize::MAX).is_err());
    }
}
