//! Fuzzes the jar reader: an arbitrary archive must produce an error, never a panic, an overflow
//! or an unbounded allocation, and every class it lists is read under the size cap.
//!
//! - Plan: [0006, Step 2](../../docs/plans/pending/0006-java-archunit.md#step-2-the-class-file-reader-the-jar-reader-and-the-jdk-snapshots-6b)
//! - Architecture: [Security posture](../../docs/architecture.md#security-posture)
//! - Decision: [ADR-0042](../../docs/adr/0042-the-java-class-file-reader-is-hand-written.md)
//! - Requirement: [NFR-SEC-01](../../docs/prd.md#nfr-sec-01)
#![no_main]

use libfuzzer_sys::fuzz_target;
use rb_extract_java::classfile::read_class;
use rb_extract_java::jar::Jar;

fuzz_target!(|data: &[u8]| {
    let Ok(mut jar) = Jar::open(std::io::Cursor::new(data)) else {
        return;
    };
    for name in jar.classes().into_iter().take(16) {
        if let Ok(Some(bytes)) = jar.class(&name) {
            let _ = read_class(&bytes);
        }
    }
});
