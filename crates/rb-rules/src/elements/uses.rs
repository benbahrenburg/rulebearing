//! Who uses what: the calls, method references and field accesses of the code layer, indexed from
//! both ends, and the dependencies of types and modules indexed from their targets.
//!
//! - Architecture: [The rule engine](../../../../docs/architecture.md#the-rule-engine)
//! - Plan: [0006, Step 5](../../../../docs/plans/pending/0006-java-archunit.md#step-5-archunits-additions-to-the-element-vocabulary-6c)
//! - Decision: [ADR-0043](../../../../docs/adr/0043-archunit-vocabulary-in-the-graph-and-the-rules.md)
//!   items 10 and 11 (what is known of a target outside the run)
//! - Requirement: [FR-RULE-11](../../../../docs/prd.md#fr-rule-11)
//!
//! `ArchUnit` tells an access (a call, a method reference, a field read or write) from a
//! dependency (anything that names a type). [`Uses`] holds the accesses; a type's `dependencies`
//! hold the rest.

use std::collections::{BTreeMap, BTreeSet};

use rb_config::capability::judges_outside_the_run;
use rb_model::{CodeLayer, Language, Module};

/// What an access does with its target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// It calls the member.
    Call,
    /// It refers to the member without calling it (`Foo::bar`).
    Reference,
    /// It reads the field.
    Get,
    /// It writes the field.
    Set,
}

impl How {
    /// Whether the target is a field.
    pub const fn is_field(self) -> bool {
        matches!(self, Self::Get | Self::Set)
    }
}

/// One access.
#[derive(Debug, Clone, Copy)]
pub struct Use<'a> {
    /// The member that contains it.
    pub from: &'a str,
    /// The type that declares `from`; `from` itself for a module-level function.
    pub origin: &'a str,
    /// The member as the code names it.
    pub to: &'a str,
    /// The type `to` names, which may only inherit the member.
    pub owner: &'a str,
    /// The member that is declared: `to`, or what an inherited one resolves to.
    pub declared: &'a str,
    /// What the access does.
    pub how: How,
    /// Whether the member is declared by the run.
    pub known: bool,
    /// The language of the code that contains it.
    pub language: Language,
}

/// What the name of a member outside the run says about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outside<'a> {
    /// The full name.
    pub key: &'a str,
    /// The type it is accessed on.
    pub owner: &'a str,
    /// The simple name.
    pub name: &'a str,
    /// The parameter types as written, between the parentheses.
    pub parameters: &'a str,
    /// Whether it is a field.
    pub field: bool,
    /// The language of the code that uses it.
    pub language: Language,
}

/// The type, the simple name and the parameters in a member's full name:
/// `System.Void Ns.Type::Run(System.Int32)`, `com.x.Foo$Bar.run(int, long)`, `com.x.Foo.field`.
fn parts(full_name: &str) -> (&str, &str, &str) {
    let (head, parameters) = full_name
        .split_once('(')
        .map_or((full_name, ""), |(head, rest)| {
            (head, rest.strip_suffix(')').unwrap_or(rest))
        });
    if let Some((left, name)) = head.rsplit_once("::") {
        // The return type is in front of the declaring type.
        let owner = left.rsplit(' ').next().unwrap_or(left);
        return (owner, name, parameters);
    }
    let (owner, name) = head.rsplit_once('.').unwrap_or(("", head));
    (owner, name, parameters)
}

/// The simple name in a member's full name.
pub fn simple_name(full_name: &str) -> &str {
    parts(full_name).1
}

/// The generic definition of a type name: ``Ns.Box`1<Ns.A>`` is ``Ns.Box`1``.
pub fn generic_definition(name: &str) -> &str {
    name.split('<').next().unwrap_or(name)
}

/// The type a rule judges when `name` is what a member is called on: the generic definition, and
/// for an array in the class file's spelling (`[Lcom.x.Foo;`) the type it holds, whose package
/// `ArchUnit` gives the array. An array of primitives is judged by `java.lang.Object`, which has
/// the methods it can be called on and the package `ArchUnit` gives it.
fn judged_type(name: &str) -> &str {
    let element = name.trim_start_matches('[');
    if element.len() == name.len() {
        return generic_definition(name);
    }
    element
        .strip_prefix('L')
        .and_then(|e| e.strip_suffix(';'))
        .unwrap_or("java.lang.Object")
}

/// The accesses of a code layer and the dependents of its types and modules.
#[derive(Debug, Default)]
pub struct Uses<'a> {
    from: BTreeMap<&'a str, Vec<Use<'a>>>,
    to: BTreeMap<&'a str, Vec<Use<'a>>>,
    dependents: BTreeMap<&'a str, BTreeSet<&'a str>>,
    outside: BTreeMap<&'a str, Outside<'a>>,
    inherited: BTreeSet<&'a str>,
}

impl<'a> Uses<'a> {
    /// Indexes `code` and `modules`.
    pub fn new(code: &'a CodeLayer, modules: &'a [Module]) -> Self {
        let owner_of: BTreeMap<&str, &str> = code
            .members
            .iter()
            .filter_map(|m| {
                m.full_name
                    .as_deref()
                    .map(|f| (f, m.declaring_type.as_str()))
            })
            .collect();
        let functions: BTreeSet<&str> = code
            .types
            .iter()
            .filter(|t| t.kind == "function")
            .map(|t| t.full_name.as_str())
            .collect();
        let owner = |member: &'a str| -> &'a str {
            owner_of.get(member).copied().unwrap_or_else(|| {
                if functions.contains(member) {
                    member
                } else {
                    judged_type(parts(member).0)
                }
            })
        };
        let mut found = Self::default();
        let calls = code.calls.iter().map(|c| {
            let how = if c.reference {
                How::Reference
            } else {
                How::Call
            };
            (&c.from, &c.to, c.declared.as_ref(), how, &c.location)
        });
        let accesses = code.accesses.iter().map(|a| {
            let how = if a.mode == "set" { How::Set } else { How::Get };
            (&a.from, &a.to, a.declared.as_ref(), how, &a.location)
        });
        for (from, to, declared, how, location) in calls.chain(accesses) {
            let declared = declared.map_or(to.as_str(), String::as_str);
            let one = Use {
                from,
                origin: owner(from),
                to,
                owner: owner(to),
                declared,
                how,
                known: owner_of.contains_key(declared) || functions.contains(declared),
                language: location.language,
            };
            found.from.entry(from).or_default().push(one);
            found.to.entry(declared).or_default().push(one);
            if one.known && one.to != one.declared {
                found.inherited.insert(one.to);
            }
            if !one.known && judges_outside_the_run(Some(one.language)) {
                let (_, name, parameters) = parts(to);
                found.outside.entry(to).or_insert(Outside {
                    key: to,
                    owner: one.owner,
                    name,
                    parameters,
                    field: how.is_field(),
                    language: one.language,
                });
            }
        }
        for ty in code.types.iter().filter(|t| t.referenced != Some(true)) {
            for dependency in &ty.dependencies {
                found
                    .dependents
                    .entry(&dependency.target)
                    .or_default()
                    .insert(&ty.full_name);
            }
        }
        for module in modules {
            for dependency in &module.dependencies {
                found
                    .dependents
                    .entry(&dependency.resolved)
                    .or_default()
                    .insert(&module.source);
            }
        }
        found
    }

    /// The accesses a member contains.
    pub fn by(&self, member: &str) -> &[Use<'a>] {
        self.from.get(member).map_or(&[], Vec::as_slice)
    }

    /// The accesses that reach a member the run declares.
    pub fn of(&self, member: &str) -> &[Use<'a>] {
        self.to.get(member).map_or(&[], Vec::as_slice)
    }

    /// The types that depend on a type, or the modules that import a module.
    pub fn dependents(&self, target: &str) -> impl Iterator<Item = &'a str> {
        self.dependents.get(target).into_iter().flatten().copied()
    }

    /// The members outside the run that a rule can choose, by full name.
    pub fn outside(&self) -> impl Iterator<Item = Outside<'a>> {
        self.outside.values().copied()
    }

    /// Whether `name` is a member a rule can name though no type declares it under that name: one
    /// outside the run, or one the code reaches through a type that inherits it.
    pub fn is_named(&self, name: &str) -> bool {
        self.outside.contains_key(name) || self.inherited.contains(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_name_splits_in_every_languages_spelling() {
        for (full_name, want) in [
            (
                "System.Void Ns.Type::Run(System.Int32)",
                ("Ns.Type", "Run", "System.Int32"),
            ),
            (
                "System.Void Ns.Box`1<Ns.A>::.ctor()",
                ("Ns.Box`1<Ns.A>", ".ctor", ""),
            ),
            (
                "com.x.Foo$Bar.run(int, java.util.List)",
                ("com.x.Foo$Bar", "run", "int, java.util.List"),
            ),
            (
                "java.lang.Object.<init>()",
                ("java.lang.Object", "<init>", ""),
            ),
            ("com.x.Foo.field", ("com.x.Foo", "field", "")),
            ("run", ("", "run", "")),
        ] {
            assert_eq!(parts(full_name), want, "{full_name}");
        }
        assert_eq!(generic_definition("Ns.Box`1<Ns.A>"), "Ns.Box`1");
        assert_eq!(generic_definition("Ns.A"), "Ns.A");
        for (name, want) in [
            ("Ns.Box`1<Ns.A>", "Ns.Box`1"),
            ("com.x.Foo", "com.x.Foo"),
            ("[Lcom.x.Foo;", "com.x.Foo"),
            ("[[Lcom.x.Foo$Bar;", "com.x.Foo$Bar"),
            ("[I", "java.lang.Object"),
        ] {
            assert_eq!(judged_type(name), want, "{name}");
        }
    }
}
