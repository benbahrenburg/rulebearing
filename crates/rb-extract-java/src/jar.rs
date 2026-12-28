//! Reading classes from a jar.
//!
//! - Decision: [ADR-0042](../../../docs/adr/0042-the-java-class-file-reader-is-hand-written.md)
//! - Architecture: [Security posture](../../../docs/architecture.md#security-posture)
//! - Requirements: [FR-EXT-JV-02](../../../docs/prd.md#fr-ext-jv-02), [NFR-SEC-01](../../../docs/prd.md#nfr-sec-01)
//!
//! Only entries whose name ends in `.class` are read. What an entry says about its size is not
//! believed: reading stops at [`MAX_ENTRY`], and a jar whose classes add up to more than
//! [`MAX_JAR`] is refused, so an archive bomb is an error that names the jar.

use std::io::{Read, Seek};

use zip::ZipArchive;

/// The most one class may hold uncompressed. The JVM's own limits keep a class far below it.
pub const MAX_ENTRY: u64 = 32 * 1024 * 1024;

/// The most a jar's classes may hold together uncompressed.
pub const MAX_JAR: u64 = 2 * 1024 * 1024 * 1024;

/// Why a jar could not be read.
#[derive(Debug, thiserror::Error)]
pub enum JarError {
    /// It is not a readable archive.
    #[error("not a readable jar: {0}")]
    Archive(#[from] zip::result::ZipError),
    /// An entry could not be read.
    #[error("entry `{entry}` could not be read: {source}")]
    Entry {
        /// The entry.
        entry: String,
        /// The reason.
        source: std::io::Error,
    },
    /// An entry or the whole jar is larger than the limit.
    #[error("`{what}` holds more than {limit} bytes uncompressed; no class file is that large")]
    TooLarge {
        /// The entry, or `the jar`.
        what: String,
        /// The limit.
        limit: u64,
    },
}

/// An open jar.
pub struct Jar<R> {
    archive: ZipArchive<R>,
    read: u64,
    limits: (u64, u64),
}

impl<R: Read + Seek> Jar<R> {
    /// Opens a jar.
    ///
    /// # Errors
    /// When it is not an archive.
    pub fn open(source: R) -> Result<Self, JarError> {
        Self::with_limits(source, MAX_ENTRY, MAX_JAR)
    }

    fn with_limits(source: R, entry: u64, jar: u64) -> Result<Self, JarError> {
        Ok(Self {
            archive: ZipArchive::new(source)?,
            read: 0,
            limits: (entry, jar),
        })
    }

    /// The classes, as dotted names, sorted. Another version's classes
    /// (`META-INF/versions/9/...`) and `module-info` are left out.
    pub fn classes(&self) -> Vec<String> {
        let mut found: Vec<String> = self
            .archive
            .file_names()
            .filter_map(Result::ok)
            .filter(|n| !n.starts_with("META-INF/"))
            .filter_map(|n| n.strip_suffix(".class").map(str::to_owned))
            .filter(|n| n != "module-info")
            .map(|n| n.replace('/', "."))
            .collect();
        found.sort();
        found.dedup();
        found
    }

    /// The bytes of a class the jar holds, by its dotted name; `None` when it holds none.
    ///
    /// # Errors
    /// When the entry cannot be decompressed or is over a limit.
    pub fn class(&mut self, name: &str) -> Result<Option<Vec<u8>>, JarError> {
        let entry = format!("{}.class", name.replace('.', "/"));
        let file = match self.archive.by_name(&entry) {
            Ok(file) => file,
            Err(zip::result::ZipError::FileNotFound) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let (limit, jar_limit) = self.limits;
        let mut bytes = Vec::new();
        file.take(limit.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|source| JarError::Entry {
                entry: entry.clone(),
                source,
            })?;
        let length = bytes.len() as u64;
        if length > limit {
            return Err(JarError::TooLarge { what: entry, limit });
        }
        self.read = self.read.saturating_add(length);
        if self.read > jar_limit {
            return Err(JarError::TooLarge {
                what: "the jar".to_owned(),
                limit: jar_limit,
            });
        }
        Ok(Some(bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::write::{SimpleFileOptions, ZipWriter};

    fn jar(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in entries {
            let started = writer.start_file(*name, SimpleFileOptions::default());
            assert!(started.is_ok() && writer.write_all(bytes).is_ok());
        }
        writer.finish().map(Cursor::into_inner).unwrap_or_default()
    }

    #[test]
    fn classes_are_listed_and_read_by_name() -> Result<(), JarError> {
        let bytes = jar(&[
            ("b/C$D.class", b"two"),
            ("a/B.class", b"one"),
            ("a/readme.txt", b"x"),
            ("module-info.class", b"m"),
            ("META-INF/versions/9/a/B.class", b"nine"),
        ]);
        let mut jar = Jar::open(Cursor::new(bytes))?;
        assert_eq!(jar.classes(), ["a.B", "b.C$D"]);
        assert_eq!(jar.class("a.B")?.as_deref(), Some(&b"one"[..]));
        assert_eq!(jar.class("b.C$D")?.as_deref(), Some(&b"two"[..]));
        assert!(jar.class("a.Missing")?.is_none());
        Ok(())
    }

    #[test]
    fn a_bomb_is_an_error_that_names_the_entry_or_the_jar() -> Result<(), JarError> {
        let zeros = vec![0u8; 5000];
        let bytes = jar(&[
            ("a/A.class", &zeros),
            ("a/B.class", &zeros),
            ("a/C.class", b"x"),
        ]);
        let mut one = Jar::with_limits(Cursor::new(bytes.clone()), 4999, u64::MAX)?;
        let error = one.class("a.A").err().map(|e| e.to_string());
        assert_eq!(
            error.as_deref(),
            Some(
                "`a/A.class` holds more than 4999 bytes uncompressed; no class file is that large"
            )
        );
        assert!(one.class("a.C")?.is_some());
        let mut all = Jar::with_limits(Cursor::new(bytes), 5000, 9999)?;
        assert!(all.class("a.A")?.is_some());
        let error = all.class("a.B").err().map(|e| e.to_string());
        assert!(error.is_some_and(|e| e.starts_with("`the jar` holds more than 9999")));
        Ok(())
    }

    #[test]
    fn what_is_not_an_archive_says_so() {
        let error = Jar::open(Cursor::new(b"not a jar".to_vec()))
            .err()
            .map(|e| e.to_string());
        assert!(error.is_some_and(|e| e.starts_with("not a readable jar")));
    }
}
