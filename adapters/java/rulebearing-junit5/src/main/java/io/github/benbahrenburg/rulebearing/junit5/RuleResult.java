package io.github.benbahrenburg.rulebearing.junit5;

import static org.junit.jupiter.api.Assertions.fail;

import java.util.List;
import java.util.Optional;
import org.junit.jupiter.api.DynamicTest;

/** One rule of a run: a test case of the {@code junit} reporter. */
public final class RuleResult {
  private final String name;
  private final String family;
  private final List<String> problems;
  private final String output;

  RuleResult(String name, String family, List<String> problems, String output) {
    this.name = name;
    this.family = family;
    this.problems = List.copyOf(problems);
    this.output = output;
  }

  /**
   * The rule's name, with {@code #2} and so on for a later rule of the same name.
   *
   * @return the name
   */
  public String name() {
    return name;
  }

  /**
   * The part of the configuration the rule is in.
   *
   * @return for example {@code forbidden} or {@code elements}
   */
  public String family() {
    return family;
  }

  /**
   * Why the rule fails: its {@code fix} and first violations, or the reason it could not be checked
   * (it is vacuous, it expired, its ratchet has no budget).
   *
   * @return empty when the rule holds
   */
  public Optional<String> message() {
    return problems.isEmpty() ? Optional.empty() : Optional.of(String.join("\n", problems));
  }

  /**
   * What the rule reports without failing: warn, info and known findings.
   *
   * @return one finding per line, or an empty string
   */
  public String output() {
    return output;
  }

  /** Prints {@link #output} and fails with {@link #message} when the rule does not hold. */
  public void check() {
    if (!output.isEmpty()) {
      System.out.println(output);
    }
    message().ifPresent(message -> fail(message));
  }

  /**
   * This rule as a test named after it.
   *
   * @return a test that calls {@link #check}
   */
  public DynamicTest toTest() {
    return DynamicTest.dynamicTest(name, this::check);
  }

  @Override
  public String toString() {
    return name;
  }
}
