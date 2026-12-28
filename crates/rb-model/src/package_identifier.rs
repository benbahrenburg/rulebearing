//! `ArchUnit`'s package identifiers (`com.shop..service.(*)..`) as regular expressions.
//!
//! - Architecture: [The rule language](../../../docs/architecture.md#the-rule-engine)
//! - Decisions: [ADR-0016](../../../docs/adr/0016-linear-time-regex-and-strict-compat.md) (the
//!   linear-time engine only), [ADR-0043](../../../docs/adr/0043-archunit-vocabulary-in-the-graph-and-the-rules.md)
//! - Requirements: [FR-RULE-11](../../../docs/prd.md#fr-rule-11), [FR-EXT-JV-01](../../../docs/prd.md#fr-ext-jv-01)
//! - Specification: `PackageMatcher` and `PackageMatcherTest` in `ArchUnit` 1.5.1
//!
//! | Identifier | Regular expression | Matches |
//! | --- | --- | --- |
//! | `.` | `\.` | one dot |
//! | `*` | `\w+` | one or more characters of a segment, never a dot |
//! | `..` | `(?:(?:^\w*)?\.(?:\w+\.)*(?:\w*$)?)?` | any number of packages, none included |
//! | `(*)`, `(a\|b*)` | a capturing group | what the group matched |
//! | `(**)` | `(\w+(?:\.\w+)*)` | one or more segments, captured |
//! | `[a\|b*]` | `(?:a\|b\w+)` | one of the alternatives |
//!
//! The whole expression is anchored at both ends. `\w` is written as its ASCII class, which is
//! what it means in Java and not what it means in the `regex` crate.

/// Why a package identifier is not one, in `ArchUnit`'s words.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("package identifier `{identifier}` {reason}")]
pub struct PackageIdentifierError {
    /// The identifier.
    pub identifier: String,
    /// What is wrong with it.
    pub reason: &'static str,
}

const WORD: &str = "[A-Za-z0-9_]";

fn reject(identifier: &str) -> Option<&'static str> {
    if identifier.contains("...") {
        return Some("may not contain more than two `.` in a row");
    }
    if identifier.replace("(**)", "").contains("**") {
        return Some("may not contain more than one `*` in a row");
    }
    if identifier.contains("(..)") {
        return Some("does not support capturing with `(..)`; use `(**)` instead");
    }
    let mut open: Option<(char, bool)> = None;
    for c in identifier.chars() {
        match (c, &mut open) {
            ('(' | '[', Some(_)) => {
                return Some("does not support nesting `()` or `[]` within other `()` or `[]`");
            }
            ('(', None) => open = Some((')', false)),
            ('[', None) => open = Some((']', false)),
            (')' | ']', Some((close, alternatives))) if *close == c => {
                if c == ']' && !*alternatives {
                    return Some("needs at least two alternatives, separated by `|`, inside `[]`");
                }
                open = None;
            }
            (')' | ']', _) => return Some("has a closing bracket that nothing opens"),
            ('|', None) => return Some("only supports `|` inside `[]` or `()`"),
            ('|', Some((_, alternatives))) => *alternatives = true,
            ('*' | '.', _) => {}
            (c, _) if c.is_alphanumeric() || matches!(c, '_' | '$') => {}
            _ => return Some("may only hold Java identifier characters and `. * ( ) [ ] |`"),
        }
    }
    if open.is_some() {
        return Some("has an opening bracket that nothing closes");
    }
    None
}

/// The anchored regular expression that matches the package names `identifier` matches, with one
/// capturing group per `(...)`.
///
/// # Errors
/// When `ArchUnit` would reject the identifier.
pub fn to_regex(identifier: &str) -> Result<String, PackageIdentifierError> {
    if let Some(reason) = reject(identifier) {
        return Err(PackageIdentifierError {
            identifier: identifier.to_owned(),
            reason,
        });
    }
    let mut out = String::from("^");
    let mut rest = identifier;
    while let Some(c) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix("(**)") {
            let part = format!("({WORD}+(?:\\.{WORD}+)*)");
            out.push_str(&part);
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix("..") {
            let part = format!("(?:(?:^{WORD}*)?\\.(?:{WORD}+\\.)*(?:{WORD}*$)?)?");
            out.push_str(&part);
            rest = after;
            continue;
        }
        match c {
            '*' => {
                out.push_str(WORD);
                out.push('+');
            }
            '.' => out.push_str("\\."),
            '[' => out.push_str("(?:"),
            ']' => out.push(')'),
            '$' => out.push_str("\\$"),
            other => out.push(other),
        }
        rest = &rest[c.len_utf8()..];
    }
    out.push('$');
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn matches(identifier: &str, package: &str) -> bool {
        to_regex(identifier)
            .ok()
            .and_then(|r| regex::Regex::new(&r).ok())
            .is_some_and(|r| r.is_match(package))
    }

    fn groups(identifier: &str, package: &str) -> Option<String> {
        let regex = regex::Regex::new(&to_regex(identifier).ok()?).ok()?;
        let captures = regex.captures(package)?;
        let all: Vec<&str> = captures
            .iter()
            .skip(1)
            .map(|g| g.map_or("", |m| m.as_str()))
            .collect();
        Some(all.join(":"))
    }

    /// Every row of `PackageMatcherTest.match`.
    #[test]
    fn matches_what_archunit_matches() {
        for (identifier, package, expected) in [
            ("some.arbitrary.pkg", "some.arbitrary.pkg", true),
            ("some.arbitrary.pkg", "some.thing.different", false),
            ("some..pkg", "some.arbitrary.pkg", true),
            ("some..middle..pkg", "some.arbitrary.middle.more.pkg", true),
            ("*..pkg", "some.arbitrary.pkg", true),
            ("some..*", "some.arbitrary.pkg", true),
            ("*..pkg", "some.arbitrary.pkg.toomuch", false),
            ("toomuch.some..*", "some.arbitrary.pkg", false),
            ("*..wrong", "some.arbitrary.pkg", false),
            ("some..*", "wrong.arbitrary.pkg", false),
            ("..some", "some", true),
            ("some..", "some", true),
            ("*..some", "some", false),
            ("some..*", "some", false),
            ("..some", "asome", false),
            ("some..", "somea", false),
            ("*.*.*", "wrong.arbitrary.pkg", true),
            ("*.*.*", "wrong.arbitrary.pkg.toomuch", false),
            ("some.arbi*.pk*..", "some.arbitrary.pkg.whatever", true),
            ("some.arbi*..", "some.brbitrary.pkg", false),
            ("some.*rary.*kg..", "some.arbitrary.pkg.whatever", true),
            ("some.*rary..", "some.arbitrarz.pkg", false),
            ("some.pkg", "someepkg", false),
            ("..pkg..", "some.random.pkg.maybe.anywhere", true),
            ("..p..", "s.r.p.m.a", true),
            ("*..pkg..*", "some.random.pkg.maybe.anywhere", true),
            ("*..p..*", "s.r.p.m.a", true),
            ("..[a|b|c].pk*..", "some.a.pkg.whatever", true),
            ("..[b|c].pk*..", "some.a.pkg.whatever", false),
            ("..[a|b*].pk*..", "some.bitrary.pkg.whatever", true),
            ("..[a|b*].pk*..", "some.a.pkg.whatever", true),
            ("..[a|b*].pk*..", "some.arbitrary.pkg.whatever", false),
            ("..[*c*|*d*].pk*..", "some.anydinside.pkg.whatever", true),
            ("..[*c*|*d*].pk*..", "some.nofit.pkg.whatever", false),
        ] {
            assert_eq!(
                matches(identifier, package),
                expected,
                "{identifier} on {package}"
            );
        }
    }

    /// Every row of `PackageMatcherTest.capture_groups`.
    #[test]
    fn captures_what_archunit_captures() {
        for (identifier, package, expected) in [
            ("some.(*).pkg", "some.arbitrary.pkg", Some("arbitrary")),
            ("some.arb(*)ry.pkg", "some.arbitrary.pkg", Some("itra")),
            ("some.arb(*)ry.pkg", "some.arbit.rary.pkg", None),
            (
                "some.(*).matches.(*).pkg",
                "some.first.matches.second.pkg",
                Some("first:second"),
            ),
            ("(*).matches.(*)", "start.matches.end", Some("start:end")),
            ("(*).(*).(*).(*)", "a.b.c.d", Some("a:b:c:d")),
            ("(*)", "some", Some("some")),
            ("some.(*).pkg", "some.in.between.pkg", None),
            ("some.(**).pkg", "some.in.between.pkg", Some("in.between")),
            (
                "some.(**).pkg.(*)",
                "some.in.between.pkg.addon",
                Some("in.between:addon"),
            ),
            (
                "some(**)pkg",
                "somerandom.in.between.longpkg",
                Some("random.in.between.long"),
            ),
            ("some.(**).pkg", "somer.in.between.pkg", None),
            ("some.(**).pkg", "some.in.between.gpkg", None),
            (
                "so(*)me.(**)pkg.an(*).more",
                "soinfme.in.between.gpkg.and.more",
                Some("inf:in.between.g:d"),
            ),
            (
                "so(*)me.(**)pkg.an(*).more",
                "soinfme.in.between.gpkg.an.more",
                None,
            ),
            ("so(**)me", "some", None),
            ("so(*)me", "some", None),
            ("(**)so", "awe.some.aso", Some("awe.some.a")),
            ("so(**)", "soan.some.we", Some("an.some.we")),
            ("..(a|b).pk*.(c|d)..", "some.a.pkg.d.whatever", Some("a:d")),
            (
                "..(a|b).[p|*g].(c|d)..",
                "some.a.pkg.d.whatever",
                Some("a:d"),
            ),
            ("..[a|b|c].pk*.(c|d)..", "some.c.pkg.d.whatever", Some("d")),
            (
                "..(a|b*|cd).pk*.(**).end",
                "some.bitrary.pkg.in.between.end",
                Some("bitrary:in.between"),
            ),
            ("..(a.b|c.d).pk*", "some.a.b.pkg", Some("a.b")),
            (
                "..[application|domain.*|infrastructure].(*)..",
                "com.example.application.a.http",
                Some("a"),
            ),
            (
                "..[application|domain.*|infrastructure].(*)..",
                "com.example.domain.api.a",
                Some("a"),
            ),
            (
                "..[application|domain.*|infrastructure].(*)..",
                "com.example.domain.logic.a",
                Some("a"),
            ),
            (
                "..[application|domain.*|infrastructure].(*)..",
                "com.example.infrastructure.a.file",
                Some("a"),
            ),
        ] {
            assert_eq!(
                groups(identifier, package).as_deref(),
                expected,
                "{identifier} on {package}"
            );
        }
    }

    #[test]
    fn what_archunit_rejects_is_rejected_with_the_reason() {
        for (identifier, needle) in [
            ("some...pkg", "two `.` in a row"),
            ("some**package", "one `*` in a row"),
            ("some.(..).package", "use `(**)` instead"),
            ("some.[nonalternating].package", "two alternatives"),
            ("some.pkg|other.pkg", "inside `[]` or `()`"),
            ("some.(pkg.(other).pkg)..", "nesting"),
            ("some.(pkg.[a|b].pkg)..", "nesting"),
            ("some.[inside.(pkg).it|other.(pkg).it].pkg", "nesting"),
            ("some.[inside.[a|b].it|other].pkg", "nesting"),
            ("some#%#%#package", "identifier characters"),
            ("some.(pkg", "nothing closes"),
            ("some.pkg)", "nothing opens"),
            ("some.[a|b).pkg", "nothing opens"),
        ] {
            let error = to_regex(identifier).err().map(|e| e.to_string());
            assert!(
                error
                    .as_deref()
                    .is_some_and(|e| e.contains(needle) && e.contains(identifier)),
                "{identifier}: {error:?}"
            );
        }
    }

    #[test]
    fn a_dollar_is_a_letter_and_not_an_anchor() {
        assert!(matches("com.a$b", "com.a$b"));
        assert!(!matches("com.a$b", "com.a"));
    }

    proptest! {
        #[test]
        fn a_plain_package_matches_itself_and_what_two_dots_add(
            segments in proptest::collection::vec("[a-z][a-z0-9_]{0,5}", 1..5),
            more in proptest::collection::vec("[a-z][a-z0-9_]{0,5}", 0..4),
        ) {
            let package = segments.join(".");
            prop_assert!(matches(&package, &package));
            let mut below = segments.clone();
            below.extend(more.clone());
            let with_below = format!("{package}..");
            let with_above = format!("..{package}");
            prop_assert!(matches(&with_below, &below.join(".")));
            let mut above = more.clone();
            above.extend(segments);
            prop_assert!(matches(&with_above, &above.join(".")));
            prop_assert_eq!(matches(&package, &below.join(".")), more.is_empty());
            prop_assert_eq!(groups("(**)", &package), Some(package.clone()));
        }

        #[test]
        fn any_text_is_a_regex_or_a_named_error(text in "[a-z.*()\\[\\]|$]{0,12}") {
            if let Ok(regex) = to_regex(&text) {
                prop_assert!(regex::Regex::new(&regex).is_ok(), "{} gave {}", text, regex);
            }
        }
    }
}
