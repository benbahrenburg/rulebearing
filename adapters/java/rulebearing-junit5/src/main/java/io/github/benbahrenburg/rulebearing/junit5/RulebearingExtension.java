package io.github.benbahrenburg.rulebearing.junit5;

import java.lang.reflect.ParameterizedType;
import java.lang.reflect.Type;
import java.util.List;
import java.util.Optional;
import java.util.stream.Stream;
import org.junit.jupiter.api.DynamicTest;
import org.junit.jupiter.api.extension.ExtensionContext;
import org.junit.jupiter.api.extension.ParameterContext;
import org.junit.jupiter.api.extension.ParameterResolver;

/** Resolves the parameter of a method with {@link RulebearingRules}. */
final class RulebearingExtension implements ParameterResolver {
  @Override
  public boolean supportsParameter(ParameterContext parameter, ExtensionContext context) {
    return is(parameter, Stream.class, DynamicTest.class)
        || is(parameter, List.class, RuleResult.class);
  }

  @Override
  public Object resolveParameter(ParameterContext parameter, ExtensionContext context) {
    RulebearingRules rules =
        Optional.ofNullable(context.getRequiredTestMethod().getAnnotation(RulebearingRules.class))
            .orElseThrow(() -> new RulebearingException("The method has no @RulebearingRules."));
    List<RuleResult> results =
        RulebearingRun.load(
            RulebearingOptions.of(rules.value())
                .withGraph(rules.graph())
                .withBinary(rules.binary())
                .withDirectory(rules.directory())
                .withArguments(rules.arguments()));
    if (is(parameter, List.class, RuleResult.class)) {
      return results;
    }
    return results.stream().map(RuleResult::toTest);
  }

  private static boolean is(ParameterContext parameter, Class<?> container, Class<?> element) {
    Type type = parameter.getParameter().getParameterizedType();
    if (!(type instanceof ParameterizedType)) {
      return false;
    }
    ParameterizedType generic = (ParameterizedType) type;
    return generic.getRawType() == container && generic.getActualTypeArguments()[0] == element;
  }
}
