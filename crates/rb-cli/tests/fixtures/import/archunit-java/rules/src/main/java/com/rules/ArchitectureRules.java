package com.rules;

import static com.tngtech.archunit.lang.syntax.ArchRuleDefinition.noClasses;

import com.tngtech.archunit.lang.ArchRule;
import java.util.List;
import java.util.Objects;

/** Rules a build plugin runs; no test here names them. */
final class ArchitectureRules {
    private ArchitectureRules() {}

    static List<ArchRule> all() {
        return List.of(noCollectors(), noRequireNonNull());
    }

    static ArchRule noCollectors() {
        return noClasses().should().callMethod("java.util.stream.Collectors", "toList")
                .because(shouldUse("Stream.toList()"));
    }

    private static ArchRule noRequireNonNull() {
        return noClasses().should().callMethod(Objects.class, "requireNonNull", Object.class)
                .because(shouldUse("Assert.notNull()"));
    }

    static ArchRule notAnnotatedWith(String annotation) {
        return noClasses().should().beAnnotatedWith(annotation);
    }

    private static String shouldUse(String better) {
        return "%s should be used instead".formatted(better);
    }
}
