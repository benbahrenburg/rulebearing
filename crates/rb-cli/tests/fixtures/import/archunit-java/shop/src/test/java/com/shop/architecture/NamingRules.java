package com.shop.architecture;

import static com.tngtech.archunit.lang.syntax.ArchRuleDefinition.classes;

import com.tngtech.archunit.junit.ArchTest;
import com.tngtech.archunit.lang.ArchRule;

public class NamingRules {
    @ArchTest
    public static final ArchRule controllers = classes().that().haveNameMatching(".*Controller")
            .should().resideInAPackage("com.shop.web..");
}
