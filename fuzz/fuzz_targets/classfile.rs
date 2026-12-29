//! Fuzzes the class-file reader: arbitrary bytes must produce an error, never a panic, an
//! overflow or an unbounded allocation. The descriptor and signature grammars read every text a
//! class carries on the way, and are given the input as text as well.
//!
//! - Plan: [0006, Step 2](../../docs/plans/pending/0006-java-archunit.md#step-2-the-class-file-reader-the-jar-reader-and-the-jdk-snapshots-6b)
//! - Architecture: [Security posture](../../docs/architecture.md#security-posture)
//! - Decision: [ADR-0042](../../docs/adr/0042-the-java-class-file-reader-is-hand-written.md)
//! - Requirement: [NFR-SEC-01](../../docs/prd.md#nfr-sec-01)
#![no_main]

use libfuzzer_sys::fuzz_target;
use rb_extract_java::{classfile, descriptor, signature};

fuzz_target!(|data: &[u8]| {
    let _ = classfile::read_class(data);
    if let Ok(text) = std::str::from_utf8(data) {
        let _ = descriptor::field(text);
        let _ = descriptor::method(text);
        let _ = signature::class(text);
        let _ = signature::field(text);
        let _ = signature::method(text);
    }
});
