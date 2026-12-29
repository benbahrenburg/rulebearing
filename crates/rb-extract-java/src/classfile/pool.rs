//! The constant pool (JVMS § 4.4).
//!
//! - Decision: [ADR-0042](../../../../docs/adr/0042-the-java-class-file-reader-is-hand-written.md)
//! - Requirement: [FR-EXT-JV-02](../../../../docs/prd.md#fr-ext-jv-02)

use crate::bytes::{Read, ReadError, Reader};

/// One entry. Indices are resolved when they are asked for, each against the kind it must have,
/// so an entry that points at itself is an error and never a loop.
#[derive(Debug, Clone, Copy)]
enum Constant<'a> {
    /// Index 0, or the second slot of a `long` or `double`.
    Unused,
    Utf8(&'a [u8]),
    Integer(u32),
    Float(u32),
    Long(u64),
    Double(u64),
    Class(u16),
    String,
    /// A field, method or interface method: its class and its name and type.
    Member(u16, u16),
    NameAndType(u16, u16),
    MethodHandle(u16),
    /// `invokedynamic`'s: the bootstrap method and the name and type.
    Dynamic(u16),
    /// A module: its name.
    Module(u16),
    /// A method type or a package: known, and not read.
    Other,
}

/// The constant pool.
#[derive(Debug)]
pub struct Pool<'a> {
    entries: Vec<Constant<'a>>,
}

/// A field or method reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberRef {
    /// The class entry's text: an internal name, or an array's descriptor.
    pub owner: String,
    /// The member's name.
    pub name: String,
    /// Its descriptor.
    pub descriptor: String,
}

/// Text in the class file's modified UTF-8: a zero is two bytes, and a character outside the
/// basic plane is a surrogate pair of three bytes each.
fn text(bytes: &[u8]) -> String {
    if let Ok(plain) = std::str::from_utf8(bytes) {
        return plain.to_owned();
    }
    let byte = |i: usize| bytes.get(i).copied().map_or(0, u16::from);
    let mut units = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let first = byte(i);
        let (unit, length) = match first {
            0..=0x7F => (first, 1),
            0xC0..=0xDF => ((first & 0x1F) << 6 | byte(i + 1) & 0x3F, 2),
            0xE0..=0xEF => (
                (first & 0x0F) << 12 | (byte(i + 1) & 0x3F) << 6 | byte(i + 2) & 0x3F,
                3,
            ),
            _ => (0xFFFD, 1),
        };
        units.push(unit);
        i += length;
    }
    String::from_utf16_lossy(&units)
}

impl<'a> Pool<'a> {
    /// Reads the pool at the cursor.
    ///
    /// # Errors
    /// When it is truncated or an entry has a tag this version of the specification lacks.
    pub fn read(r: &mut Reader<'a>) -> Read<Self> {
        r.reading("constant pool");
        let count = usize::from(r.u16()?);
        let mut entries = Vec::with_capacity(count);
        entries.push(Constant::Unused);
        while entries.len() < count {
            let tag = r.u8()?;
            let entry = match tag {
                1 => {
                    let length = usize::from(r.u16()?);
                    Constant::Utf8(r.bytes(length)?)
                }
                3 => Constant::Integer(r.u32()?),
                4 => Constant::Float(r.u32()?),
                5 => Constant::Long(r.u64()?),
                6 => Constant::Double(r.u64()?),
                7 => Constant::Class(r.u16()?),
                8 => {
                    r.u16()?;
                    Constant::String
                }
                9..=11 => Constant::Member(r.u16()?, r.u16()?),
                12 => Constant::NameAndType(r.u16()?, r.u16()?),
                15 => {
                    r.u8()?;
                    Constant::MethodHandle(r.u16()?)
                }
                19 => Constant::Module(r.u16()?),
                16 | 20 => {
                    r.u16()?;
                    Constant::Other
                }
                17 | 18 => {
                    let bootstrap = r.u16()?;
                    r.u16()?;
                    Constant::Dynamic(bootstrap)
                }
                _ => return Err(r.error()),
            };
            entries.push(entry);
            if matches!(tag, 5 | 6) {
                entries.push(Constant::Unused);
            }
        }
        Ok(Self { entries })
    }

    fn at(&self, index: u16) -> Constant<'a> {
        self.entries
            .get(usize::from(index))
            .copied()
            .unwrap_or(Constant::Unused)
    }

    /// The text at `index`.
    ///
    /// # Errors
    /// When the entry is not text.
    pub fn utf8(&self, index: u16) -> Read<String> {
        match self.at(index) {
            Constant::Utf8(bytes) => Ok(text(bytes)),
            _ => Err(wrong(index)),
        }
    }

    /// The raw text at `index`, for an attribute's name.
    ///
    /// # Errors
    /// When the entry is not text.
    pub fn raw(&self, index: u16) -> Read<&'a [u8]> {
        match self.at(index) {
            Constant::Utf8(bytes) => Ok(bytes),
            _ => Err(wrong(index)),
        }
    }

    /// The name in the class entry at `index`: an internal name, or an array's descriptor.
    ///
    /// # Errors
    /// When the entry is not a class.
    pub fn class(&self, index: u16) -> Read<String> {
        match self.at(index) {
            Constant::Class(name) => self.utf8(name),
            _ => Err(wrong(index)),
        }
    }

    /// The name in the module entry at `index`.
    ///
    /// # Errors
    /// When the entry is not a module.
    pub fn module(&self, index: u16) -> Read<String> {
        match self.at(index) {
            Constant::Module(name) => self.utf8(name),
            _ => Err(wrong(index)),
        }
    }

    /// The class entry at `index`, or `None` when it is another kind of constant.
    pub fn class_if(&self, index: u16) -> Option<String> {
        self.class(index).ok()
    }

    /// The member reference at `index`.
    ///
    /// # Errors
    /// When the entry is not one, or a part of it is not what it must be.
    pub fn member(&self, index: u16) -> Read<MemberRef> {
        let Constant::Member(class, name_and_type) = self.at(index) else {
            return Err(wrong(index));
        };
        let Constant::NameAndType(name, descriptor) = self.at(name_and_type) else {
            return Err(wrong(name_and_type));
        };
        Ok(MemberRef {
            owner: self.class(class)?,
            name: self.utf8(name)?,
            descriptor: self.utf8(descriptor)?,
        })
    }

    /// The bootstrap method of the `invokedynamic` entry at `index`.
    ///
    /// # Errors
    /// When the entry is not one.
    pub fn bootstrap(&self, index: u16) -> Read<u16> {
        match self.at(index) {
            Constant::Dynamic(bootstrap) => Ok(bootstrap),
            _ => Err(wrong(index)),
        }
    }

    /// The member a method handle at `index` refers to; `None` for another kind of constant.
    pub fn handle(&self, index: u16) -> Option<MemberRef> {
        match self.at(index) {
            Constant::MethodHandle(member) => self.member(member).ok(),
            _ => None,
        }
    }

    /// An annotation element's constant as text: `tag` says how the number is meant.
    ///
    /// # Errors
    /// When the entry is not a constant of that kind.
    pub fn constant(&self, tag: u8, index: u16) -> Read<String> {
        Ok(match (tag, self.at(index)) {
            (b's', Constant::Utf8(bytes)) => text(bytes),
            (b'Z', Constant::Integer(v)) => (v != 0).to_string(),
            (b'C', Constant::Integer(v)) => char::from_u32(v).unwrap_or('\u{FFFD}').to_string(),
            (b'B' | b'I' | b'S', Constant::Integer(v)) => v.cast_signed().to_string(),
            (b'F', Constant::Float(v)) => f32::from_bits(v).to_string(),
            (b'J', Constant::Long(v)) => v.cast_signed().to_string(),
            (b'D', Constant::Double(v)) => f64::from_bits(v).to_string(),
            _ => return Err(wrong(index)),
        })
    }
}

/// The error for an index that is out of range or names another kind of entry; the offset is the
/// index, which is what `javap -v` prints.
fn wrong(index: u16) -> ReadError {
    ReadError {
        what: "constant pool index",
        offset: usize::from(index),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modified_utf8_is_decoded() {
        assert_eq!(text(b"plain"), "plain");
        assert_eq!(text("é漢".as_bytes()), "é漢");
        assert_eq!(text(&[b'a', 0xC0, 0x80, b'b']), "a\0b");
        // U+1F600 as a surrogate pair.
        assert_eq!(text(&[0xED, 0xA0, 0xBD, 0xED, 0xB8, 0x80]), "😀");
        assert_eq!(text(&[0xFF]), "\u{FFFD}");
        assert_eq!(text(&[0xE0]), "\0");
    }

    fn pool(bytes: &[u8]) -> Read<Pool<'_>> {
        Pool::read(&mut Reader::new(bytes, "test"))
    }

    #[test]
    fn a_long_takes_two_slots_and_constants_print_by_tag() {
        let mut bytes = vec![0, 6];
        bytes.push(5);
        bytes.extend((-2i64).to_be_bytes());
        bytes.push(3);
        bytes.extend((-7i32).to_be_bytes());
        bytes.push(6);
        bytes.extend(1.5f64.to_be_bytes());
        let pool = pool(&bytes);
        assert!(pool.is_ok());
        let Ok(pool) = pool else { return };
        assert_eq!(pool.constant(b'J', 1).as_deref(), Ok("-2"));
        assert!(pool.constant(b'J', 2).is_err());
        assert_eq!(pool.constant(b'I', 3).as_deref(), Ok("-7"));
        assert_eq!(pool.constant(b'Z', 3).as_deref(), Ok("true"));
        assert_eq!(pool.constant(b'D', 4).as_deref(), Ok("1.5"));
        assert!(pool.constant(b's', 4).is_err());
    }

    #[test]
    fn an_index_of_the_wrong_kind_is_an_error_that_names_it() {
        // 1: Class -> 1 (itself).
        let bytes = [0, 2, 7, 0, 1];
        let pool = pool(&bytes);
        assert!(pool.is_ok());
        let Ok(pool) = pool else { return };
        assert_eq!(
            pool.class(1).err().map(|e| e.to_string()).as_deref(),
            Some("malformed constant pool index at offset 0x1")
        );
        assert!(pool.utf8(9).is_err() && pool.raw(1).is_err());
        assert!(pool.member(1).is_err() && pool.bootstrap(1).is_err());
        assert_eq!(pool.handle(1), None);
        assert_eq!(pool.class_if(0), None);
    }

    #[test]
    fn an_unknown_tag_and_a_truncated_pool_are_errors() {
        assert!(pool(&[0, 2, 99]).is_err());
        assert!(pool(&[0, 2, 1, 0, 5, b'a']).is_err());
        assert!(pool(&[0]).is_err());
    }
}
