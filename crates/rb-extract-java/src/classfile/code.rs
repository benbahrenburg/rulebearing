//! The bytecode walker (JVMS § 6.5): the instructions that refer to another class or member.
//!
//! - Plan: [0006 § 1.4.1](../../../../docs/plans/pending/0006-java-archunit.md#141-what-the-reader-reads)
//! - Decisions: [ADR-0042](../../../../docs/adr/0042-the-java-class-file-reader-is-hand-written.md),
//!   [ADR-0043](../../../../docs/adr/0043-archunit-vocabulary-in-the-graph-and-the-rules.md)
//!   (the dependencies are `ArchUnit`'s: a cast, an array creation and a bare `new` are not)
//! - Requirement: [FR-EXT-JV-02](../../../../docs/prd.md#fr-ext-jv-02)

use super::pool::{MemberRef, Pool};
use crate::bytes::{Read, Reader};

/// What an instruction, or a handler, refers to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reference {
    /// `getfield` or `getstatic`.
    Get(MemberRef),
    /// `putfield` or `putstatic`.
    Set(MemberRef),
    /// A call of a method or constructor.
    Call(MemberRef),
    /// A method or constructor reference (`Foo::bar`).
    MethodReference(MemberRef),
    /// The body of a lambda, compiled to a method of the same class.
    Lambda(MemberRef),
    /// `instanceof`, with the class entry's text.
    InstanceOf(String),
    /// A class literal (`Foo.class`), with the class entry's text.
    ClassLiteral(String),
    /// A `catch` clause, with the exception's class entry text.
    Catch(String),
    /// An `invokedynamic`, by its bootstrap method, until the class's bootstrap methods are read.
    Dynamic(u16),
}

/// A reference and its source line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Located {
    /// The line, when the class has line numbers.
    pub line: Option<u32>,
    /// What is referred to.
    pub reference: Reference,
}

/// What a method's body refers to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Body {
    /// The lowest line in the body.
    pub first_line: Option<u32>,
    /// The references, in bytecode order, then the `catch` clauses.
    pub references: Vec<Located>,
}

/// How many operand bytes follow a fixed-length instruction; `None` for `tableswitch`,
/// `lookupswitch`, `wide` and what is not an instruction.
fn operands(opcode: u8) -> Option<usize> {
    Some(match opcode {
        // Constants, loads, stores, stack, arithmetic, conversions, comparisons and returns.
        0..=15 | 26..=53 | 59..=131 | 133..=152 | 172..=177 | 190 | 191 | 194 | 195 | 202 => 0,
        // bipush, ldc, loads and stores with an index, ret, newarray.
        16 | 18 | 21..=25 | 54..=58 | 169 | 188 => 1,
        // sipush, ldc_w, ldc2_w, iinc, branches, field access, calls, new, anewarray, checkcast,
        // instanceof, ifnull, ifnonnull.
        17 | 19 | 20 | 132 | 153..=168 | 178..=184 | 187 | 189 | 192 | 193 | 198 | 199 => 2,
        // multianewarray.
        197 => 3,
        // invokeinterface, invokedynamic, goto_w, jsr_w.
        185 | 186 | 200 | 201 => 4,
        _ => return None,
    })
}

/// Skips the operands of a variable-length instruction.
fn skip_variable(r: &mut Reader<'_>, opcode: u8) -> Read<()> {
    match opcode {
        170 | 171 => {
            // Padding to a multiple of four from the start of the code.
            let padding = (4 - r.position() % 4) % 4;
            r.bytes(padding)?;
            r.u32()?;
            let count = if opcode == 170 {
                let low = i64::from(r.u32()?.cast_signed());
                let high = i64::from(r.u32()?.cast_signed());
                (high - low).checked_add(1).map(|n| n.saturating_mul(4))
            } else {
                i64::from(r.u32()?).checked_mul(8)
            };
            let length = count
                .and_then(|n| usize::try_from(n).ok())
                .ok_or_else(|| r.error())?;
            r.bytes(length)?;
        }
        196 => {
            let widened = r.u8()?;
            r.bytes(if widened == 132 { 4 } else { 2 })?;
        }
        _ => return Err(r.error()),
    }
    Ok(())
}

/// Every reference in a body's instructions with the offset of the instruction.
fn references(code: &mut Reader<'_>, pool: &Pool<'_>) -> Read<Vec<(usize, Reference)>> {
    let mut found = Vec::new();
    while !code.is_done() {
        let at = code.position();
        let opcode = code.u8()?;
        let Some(length) = operands(opcode) else {
            skip_variable(code, opcode)?;
            continue;
        };
        let operands = code.bytes(length)?;
        let index = match operands {
            [one] => u16::from(*one),
            [high, low, ..] => u16::from_be_bytes([*high, *low]),
            [] => 0,
        };
        let reference = match opcode {
            18 | 19 => pool.class_if(index).map(Reference::ClassLiteral),
            178 | 180 => Some(Reference::Get(pool.member(index)?)),
            179 | 181 => Some(Reference::Set(pool.member(index)?)),
            182..=185 => Some(Reference::Call(pool.member(index)?)),
            186 => Some(Reference::Dynamic(pool.bootstrap(index)?)),
            193 => Some(Reference::InstanceOf(pool.class(index)?)),
            _ => None,
        };
        found.extend(reference.map(|r| (at, r)));
    }
    Ok(found)
}

/// Reads a `Code` attribute's content.
///
/// # Errors
/// When it is truncated, holds something that is not an instruction, or an instruction's operand
/// names the wrong kind of constant.
pub fn read(r: &mut Reader<'_>, pool: &Pool<'_>) -> Read<Body> {
    r.reading("bytecode");
    r.u32()?;
    let length = r.length()?;
    let mut code = r.part(length, "bytecode")?;
    let found = references(&mut code, pool)?;
    r.reading("exception table");
    let mut handlers = Vec::new();
    for _ in 0..r.u16()? {
        let start = r.u16()?;
        r.u32()?;
        let caught = r.u16()?;
        if caught != 0 {
            handlers.push((start, pool.class(caught)?));
        }
    }
    let mut lines: Vec<(u16, u32)> = Vec::new();
    r.reading("code attributes");
    for _ in 0..r.u16()? {
        let name = pool.raw(r.u16()?)?;
        let length = r.length()?;
        let mut attribute = r.part(length, "LineNumberTable")?;
        if name == b"LineNumberTable" {
            for _ in 0..attribute.u16()? {
                lines.push((attribute.u16()?, u32::from(attribute.u16()?)));
            }
        }
    }
    // Stable, so that of two lines at one offset the later entry wins, as when it is walked.
    lines.sort_by_key(|(start, _)| *start);
    let line_at = |offset: usize| {
        let after = lines.partition_point(|(start, _)| usize::from(*start) <= offset);
        after.checked_sub(1).map(|i| lines[i].1)
    };
    let mut references: Vec<Located> = found
        .into_iter()
        .map(|(at, reference)| Located {
            line: line_at(at),
            reference,
        })
        .collect();
    for (start, caught) in handlers {
        // A handler whose block starts at no line was made by the compiler (the `Throwable` of
        // a try-with-resources). Without any line numbers the two cannot be told apart.
        if lines.is_empty() || lines.iter().any(|(at, _)| *at == start) {
            references.push(Located {
                line: line_at(usize::from(start)),
                reference: Reference::Catch(caught),
            });
        }
    }
    Ok(Body {
        first_line: lines.iter().map(|(_, line)| *line).min(),
        references,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// 1 `A`, 2 class A, 3 `f`, 4 `I`, 5 name and type, 6 member, 7 `LineNumberTable`,
    /// 8 invokedynamic with bootstrap 3, 9 an int.
    const POOL: &[u8] = &[
        0, 10, 1, 0, 1, b'A', 7, 0, 1, 1, 0, 1, b'f', 1, 0, 1, b'I', 12, 0, 3, 0, 4, 9, 0, 2, 0, 5,
        1, 0, 15, b'L', b'i', b'n', b'e', b'N', b'u', b'm', b'b', b'e', b'r', b'T', b'a', b'b',
        b'l', b'e', 18, 0, 3, 0, 5, 3, 0, 0, 0, 1,
    ];

    fn body(code: &[u8], handlers: &[[u16; 4]], lines: &[(u16, u16)]) -> Read<Body> {
        let mut bytes = vec![0, 0, 0, 0];
        bytes.extend(u32::try_from(code.len()).unwrap_or(0).to_be_bytes());
        bytes.extend(code);
        bytes.extend(u16::try_from(handlers.len()).unwrap_or(0).to_be_bytes());
        bytes.extend(handlers.iter().flatten().flat_map(|v| v.to_be_bytes()));
        bytes.extend([0, 1, 0, 7]);
        bytes.extend(
            u32::try_from(2 + lines.len() * 4)
                .unwrap_or(0)
                .to_be_bytes(),
        );
        bytes.extend(u16::try_from(lines.len()).unwrap_or(0).to_be_bytes());
        for (at, line) in lines {
            bytes.extend(at.to_be_bytes());
            bytes.extend(line.to_be_bytes());
        }
        let pool = Pool::read(&mut Reader::new(POOL, "pool"))?;
        read(&mut Reader::new(&bytes, "code"), &pool)
    }

    fn member() -> MemberRef {
        MemberRef {
            owner: "A".to_owned(),
            name: "f".to_owned(),
            descriptor: "I".to_owned(),
        }
    }

    #[test]
    fn references_carry_the_line_before_them() {
        let code = [
            178, 0, 6, 181, 0, 6, 184, 0, 6, 186, 0, 8, 0, 0, 193, 0, 2, 18, 2, 18, 9, 177,
        ];
        let found = body(&code, &[], &[(6, 12), (0, 10), (14, 11)]);
        let expected = [
            (10, Reference::Get(member())),
            (10, Reference::Set(member())),
            (12, Reference::Call(member())),
            (12, Reference::Dynamic(3)),
            (11, Reference::InstanceOf("A".to_owned())),
            (11, Reference::ClassLiteral("A".to_owned())),
        ]
        .map(|(line, reference)| Located {
            line: Some(line),
            reference,
        });
        assert_eq!(
            found,
            Ok(Body {
                first_line: Some(10),
                references: expected.to_vec()
            })
        );
    }

    #[test]
    fn a_cast_an_array_and_a_bare_new_are_not_references() {
        let code = [187, 0, 2, 192, 0, 2, 189, 0, 2, 197, 0, 2, 1, 177];
        assert_eq!(body(&code, &[], &[]).map(|b| b.references), Ok(vec![]));
    }

    #[test]
    fn switches_and_wide_are_stepped_over() {
        // nop, tableswitch 0..1 (padding 2), wide iinc, wide iload, lookupswitch 1 pair, return.
        let mut code = vec![0, 170, 0, 0, 0, 0, 0, 0];
        code.extend([0, 0, 0, 0, 0, 0, 0, 1]);
        code.extend([0; 8]);
        code.extend([196, 132, 0, 1, 0, 1, 196, 21, 0, 1]);
        // 34 bytes so far; the opcode makes 35, so one byte of padding.
        code.extend([171, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
        code.extend([0; 8]);
        code.extend([180, 0, 6, 177]);
        assert_eq!(
            body(&code, &[], &[]).map(|b| b.references.len()),
            Ok(1),
            "the instruction after the switches is read in step"
        );
        // high below low.
        let mut bad = vec![170, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 9, 0, 0, 0, 1];
        bad.extend([0; 40]);
        assert!(body(&bad, &[], &[]).is_err());
        let huge = [171, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF];
        assert!(body(&huge, &[], &[]).is_err());
    }

    #[test]
    fn a_catch_is_kept_when_its_block_starts_on_a_line() {
        let code = [0, 0, 0, 177];
        let handlers = [[0, 1, 2, 2], [1, 2, 3, 2], [0, 1, 2, 0]];
        let found = body(&code, &handlers, &[(0, 5)]);
        assert_eq!(
            found.map(|b| b.references),
            Ok(vec![Located {
                line: Some(5),
                reference: Reference::Catch("A".to_owned())
            }])
        );
        let without_lines = body(&code, &handlers, &[]);
        assert_eq!(without_lines.map(|b| b.references.len()), Ok(2));
    }

    #[test]
    fn what_is_not_an_instruction_is_an_error() {
        assert!(body(&[203], &[], &[]).is_err());
        assert!(body(&[178, 0], &[], &[]).is_err());
        assert!(body(&[178, 0, 2], &[], &[]).is_err());
    }

    /// Every opcode the specification defines has a length, against JVMS § 7's table: 202
    /// instructions and `breakpoint`, less the three of variable length.
    #[test]
    fn every_defined_opcode_has_a_length() {
        let known: Vec<u8> = (0..=255).filter(|o| operands(*o).is_some()).collect();
        assert_eq!(known.len(), 203 - 3);
        for variable in [170, 171, 196, 203, 254, 255] {
            assert_eq!(operands(variable), None);
        }
    }

    proptest! {
        #[test]
        fn any_bytes_are_walked_without_a_panic(
            code in proptest::collection::vec(any::<u8>(), 0..60),
        ) {
            let _ = body(&code, &[[0, 1, 2, 2]], &[(0, 1)]);
        }
    }
}
