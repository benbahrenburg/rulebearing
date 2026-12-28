package io.github.benbahrenburg.rulebearing.junit5;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.junit.platform.engine.discovery.DiscoverySelectors.selectClass;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.stream.Collectors;
import java.util.stream.Stream;
import org.junit.jupiter.api.DynamicTest;
import org.junit.jupiter.api.Tag;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.TestFactory;
import org.junit.platform.engine.TestExecutionResult;
import org.junit.platform.testkit.engine.EngineTestKit;
import org.junit.platform.testkit.engine.Event;

/** The shared fixture of every adapter (adapters/fixture) as a JUnit run sees it. */
class RulebearingRulesTest {
  private static final String HANDLERS =
      "Call app.service instead of importing app.util.\n"
          + "RB-8e92c27e py/app/h1.py -> py/app/util.py (line 1, column 17)\n"
          + "RB-93eb92bc py/app/h2.py -> py/app/util.py (line 1, column 17)\n"
          + "RB-05560bb3 py/app/h3.py -> py/app/util.py (line 1, column 17)\n"
          + "RB-a6ae53bd py/app/h4.py -> py/app/util.py (line 1, column 17)\n"
          + "RB-74cfda84 py/app/h5.py -> py/app/util.py (line 1, column 17)\n"
          + "... and 2 more";

  /** The tests of a class by name, each with the message it failed with or an empty string. */
  private static Map<String, String> outcomes(Class<?> testClass) {
    Map<String, String> outcomes = new LinkedHashMap<>();
    EngineTestKit.engine("junit-jupiter")
        .selectors(selectClass(testClass))
        .execute()
        .testEvents()
        .finished()
        .stream()
        .forEach(event -> outcomes.put(event.getTestDescriptor().getDisplayName(), failure(event)));
    return outcomes;
  }

  private static String failure(Event event) {
    return event
        .getRequiredPayload(TestExecutionResult.class)
        .getThrowable()
        .map(Throwable::getMessage)
        .orElse("");
  }

  @Test
  void everyRuleIsATestThatFailsWithTheJunitText() {
    Map<String, String> expected = new LinkedHashMap<>();
    expected.put("handlers-not-to-util", HANDLERS);
    expected.put("api-not-to-util", "");
    expected.put(
        "nothing-matches",
        "rule `nothing-matches` is vacuous: its from side matched nothing, so it checks nothing"
            + " (ADR-0007)");
    expected.put("util-is-a-leaf", "");
    expected.put(
        "classes-are-pascal-case",
        "Rename the class in PascalCase.\n"
            + "RB-dc4cc984 py/app/shapes.py -> app.shapes.shape (line 1, column 7)");
    Map<String, String> found = outcomes(Fixture.class);
    assertEquals(expected, found);
    assertEquals(List.copyOf(expected.keySet()), List.copyOf(found.keySet()));
  }

  @Test
  void rulesOfOneNameAreToldApart() {
    Map<String, String> found = outcomes(Unnamed.class);
    assertEquals(
        List.of("unnamed", "unnamed#2", "unnamed#3", "unnamed#4"), List.copyOf(found.keySet()));
    // Another rule name gives the violations other ids; the rest of the text is the same.
    assertEquals(
        HANDLERS.replaceAll("RB-\\w+", ""), found.get("unnamed").replaceAll("RB-\\w+", ""));
    assertTrue(found.get("unnamed#2").isEmpty());
  }

  @Test
  void theResultsCanBeReadWithoutRunningThem() {
    assertEquals(Map.of("results(List)", ""), outcomes(AsResults.class));
  }

  @Test
  void anotherParameterIsNotResolved() {
    String failure = outcomesOfContainer(OtherParameter.class);
    assertTrue(failure.contains("No ParameterResolver registered"), failure);
  }

  private static String outcomesOfContainer(Class<?> testClass) {
    return EngineTestKit.engine("junit-jupiter")
        .selectors(selectClass(testClass))
        .execute()
        .containerEvents()
        .failed()
        .stream()
        .map(RulebearingRulesTest::failure)
        .collect(Collectors.joining());
  }

  @Tag("fixture")
  static class Fixture {
    @TestFactory
    @RulebearingRules("adapters/fixture/rulebearing.yaml")
    Stream<DynamicTest> rules(Stream<DynamicTest> rules) {
      return rules;
    }
  }

  @Tag("fixture")
  static class Unnamed {
    @TestFactory
    @RulebearingRules("adapters/fixture/unnamed.yaml")
    Stream<DynamicTest> rules(Stream<DynamicTest> rules) {
      return rules;
    }
  }

  @Tag("fixture")
  static class AsResults {
    @Test
    @RulebearingRules("adapters/fixture/rulebearing.yaml")
    void results(List<RuleResult> results) {
      RuleResult warned = results.get(1);
      assertEquals("api-not-to-util", warned.toString());
      assertEquals("forbidden", warned.family());
      assertTrue(warned.message().isEmpty());
      assertEquals(
          "warn: RB-60d21066 py/api/view.py -> py/app/util.py (line 1, column 17)",
          warned.output());
    }
  }

  @Tag("fixture")
  static class OtherParameter {
    @TestFactory
    @RulebearingRules("adapters/fixture/rulebearing.yaml")
    Stream<DynamicTest> rules(List<String> rules) {
      return Stream.empty();
    }
  }
}
