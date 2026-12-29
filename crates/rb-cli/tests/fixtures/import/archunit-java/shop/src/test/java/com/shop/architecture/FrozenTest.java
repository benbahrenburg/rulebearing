package com.shop.architecture;

import static com.tngtech.archunit.lang.syntax.ArchRuleDefinition.noClasses;
import static com.tngtech.archunit.library.freeze.FreezingArchRule.freeze;

import com.shop.domain.Order;
import com.tngtech.archunit.core.domain.JavaClasses;
import com.tngtech.archunit.core.importer.ClassFileImporter;
import com.tngtech.archunit.lang.ArchRule;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

class FrozenTest {
    private JavaClasses classes;

    @BeforeEach
    void read() {
        classes = new ClassFileImporter().importPackagesOf(Order.class);
    }

    @Test
    void nothing_uses_the_data() {
        ArchRule rule = freeze(noClasses().should().dependOnClassesThat().resideInAPackage("..data.."));
        rule.check(classes);
    }

    @Test
    void frozen_without_a_store() {
        freeze(noClasses().should().bePublic().as("Nothing is public")).check(classes);
    }

    @Test
    void frozen_in_a_database() {
        freeze(noClasses().should().bePrivate()).persistIn(new DatabaseStore()).check(classes);
    }

    @Test
    void only_the_web_uses_orders() {
        com.tngtech.archunit.lang.syntax.ArchRuleDefinition.classes().that().belongToAnyOf(Order.class)
                .should().onlyHaveDependentClassesThat().resideInAPackage("..web..").check(classes);
    }
}
