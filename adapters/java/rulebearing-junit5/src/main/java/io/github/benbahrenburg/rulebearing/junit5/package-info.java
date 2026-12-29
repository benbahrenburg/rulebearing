/**
 * Each architecture rule as a test in a JUnit run.
 *
 * <p>The adapter runs {@code rulebearing cruise --output-type junit} and hands its test cases to
 * JUnit, so a test fails with exactly the text the {@code junit} reporter writes for the rule. It
 * never evaluates a rule (docs/adr/0010-crate-layout-and-extractor-boundary.md, rule 4). Start with
 * {@link io.github.benbahrenburg.rulebearing.junit5.RulebearingRules}.
 */
package io.github.benbahrenburg.rulebearing.junit5;
