/**
 * Finds and runs the Rulebearing binary for this machine.
 *
 * <p>The binary comes from {@code RULEBEARING_BINARY}, or from the platform jar on the class path:
 * {@code io.github.benbahrenburg:rulebearing} with the classifier {@link
 * io.github.benbahrenburg.rulebearing.Platform} names. Nothing here re-implements a subcommand
 * (docs/adr/0010-crate-layout-and-extractor-boundary.md, rule 4); the packages are described in
 * wrappers/maven/README.md and docs/adr/0044-maven-central-coordinates.md.
 */
package io.github.benbahrenburg.rulebearing;
