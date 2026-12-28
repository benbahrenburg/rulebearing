//! One form for element rules that mean the same, to compare an imported rule with its ported one.
//!
//! - Plan: [0006, Step 8](../../../../docs/plans/pending/0006-java-archunit.md#step-8-import-archunit-for-java-archunitproperties-the-freeze-store-6e)
//! - Decision: [ADR-0009](../../../../docs/adr/0009-conformance-suites-as-specification.md)

use rb_config::elements::{Concept, Expr, Objects, Operand, Selector};

/// An expression with `all` inside `all` and `any` inside `any` flattened and in one order (every
/// order means the same), a denied test as its `not…` key, and an assembly named by its simple name
/// (`resideInAssembly` matches either).
pub fn normal(expr: &Expr) -> Expr {
    let flat = |items: &[Expr], any: bool| {
        let mut out = Vec::new();
        for item in items.iter().map(normal) {
            match item {
                Expr::Any(inner) if any => out.extend(inner),
                Expr::All(inner) if !any => out.extend(inner),
                other => out.push(other),
            }
        }
        out.sort_by_cached_key(|item| format!("{item:?}"));
        out
    };
    match expr {
        Expr::All(items) => Expr::All(flat(items, false)),
        Expr::Any(items) => Expr::Any(flat(items, true)),
        Expr::Not(inner) => match normal(inner) {
            Expr::Test(mut test) => {
                test.negated = !test.negated;
                Expr::Test(test)
            }
            other => Expr::Not(Box::new(other)),
        },
        Expr::Test(test) => {
            let mut test = test.clone();
            // `areNot…`, `not…` and a `not` around it are one test; the concept and the sign say it.
            test.key = String::new();
            test.operand = match &test.operand {
                Operand::Names(names) if test.concept == Concept::ResideInAssembly => {
                    Operand::Names(
                        names
                            .iter()
                            .map(|n| n.split(',').next().unwrap_or(n).to_owned())
                            .collect(),
                    )
                }
                // An imported selector inside a rule names the language, which a ported one, over a
                // graph of one language, leaves out.
                Operand::Objects(Objects::Selector(selector)) => {
                    let mut selector = normal_selector(selector);
                    selector.languages.clear();
                    Operand::Objects(Objects::Selector(Box::new(selector)))
                }
                other => other.clone(),
            };
            Expr::Test(test)
        }
    }
}

/// [`normal`] of the selector's `where`.
pub fn normal_selector(selector: &Selector) -> Selector {
    let mut selector = selector.clone();
    selector.where_ = selector.where_.as_ref().map(normal);
    selector
}
