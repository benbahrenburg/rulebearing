package io.github.benbahrenburg.rulebearing.junit5;

import java.lang.annotation.Documented;
import java.lang.annotation.ElementType;
import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;
import java.lang.annotation.Target;
import org.junit.jupiter.api.extension.ExtendWith;

/**
 * Hands the rules of a configuration to a test method as tests, one per rule.
 *
 * <pre>{@code
 * class ArchitectureTest {
 *   @TestFactory
 *   @RulebearingRules("rulebearing.yaml")
 *   Stream<DynamicTest> rules(Stream<DynamicTest> rules) {
 *     return rules;
 *   }
 * }
 * }</pre>
 *
 * <p>The parameter is a {@code Stream<DynamicTest>} or a {@code List<RuleResult>}. {@link
 * RulebearingRun} gives the same results without the annotation.
 */
@Documented
@Target(ElementType.METHOD)
@Retention(RetentionPolicy.RUNTIME)
@ExtendWith(RulebearingExtension.class)
public @interface RulebearingRules {
  /**
   * The configuration file.
   *
   * @return a path as {@link RulebearingOptions} looks it up
   */
  String value() default "rulebearing.yaml";

  /**
   * A graph document to evaluate instead of extracting one.
   *
   * @return its path, or empty to extract
   */
  String graph() default "";

  /**
   * The binary to run.
   *
   * @return its path, or empty for the one {@link RulebearingOptions#withBinary} describes
   */
  String binary() default "";

  /**
   * Where to run.
   *
   * @return a directory, or empty for the configuration's
   */
  String directory() default "";

  /**
   * More arguments for {@code cruise}.
   *
   * @return the arguments
   */
  String[] arguments() default {};
}
