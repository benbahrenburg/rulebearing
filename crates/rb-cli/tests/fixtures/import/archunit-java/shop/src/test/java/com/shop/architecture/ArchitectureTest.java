package com.shop.architecture;

import static com.tngtech.archunit.core.domain.JavaClass.Predicates.resideInAPackage;
import static com.tngtech.archunit.core.domain.JavaClass.Predicates.simpleNameEndingWith;
import static com.tngtech.archunit.lang.syntax.ArchRuleDefinition.classes;
import static com.tngtech.archunit.lang.syntax.ArchRuleDefinition.fields;
import static com.tngtech.archunit.lang.syntax.ArchRuleDefinition.methods;
import static com.tngtech.archunit.lang.syntax.ArchRuleDefinition.noClasses;
import static com.tngtech.archunit.lang.syntax.ArchRuleDefinition.priority;
import static com.tngtech.archunit.library.Architectures.layeredArchitecture;
import static com.tngtech.archunit.library.Architectures.onionArchitecture;
import static com.tngtech.archunit.library.GeneralCodingRules.NO_CLASSES_SHOULD_USE_JAVA_UTIL_LOGGING;
import static com.tngtech.archunit.library.dependencies.SlicesRuleDefinition.slices;
import static com.tngtech.archunit.library.plantuml.rules.PlantUmlArchCondition.Configuration.consideringOnlyDependenciesInDiagram;
import static com.tngtech.archunit.library.plantuml.rules.PlantUmlArchCondition.adhereToPlantUmlDiagram;

import com.shop.data.OrderRepository;
import com.shop.data.Table;
import com.shop.domain.Order;
import com.tngtech.archunit.base.DescribedPredicate;
import com.tngtech.archunit.core.domain.JavaClass;
import com.tngtech.archunit.core.domain.JavaClasses;
import com.tngtech.archunit.core.domain.JavaModifier;
import com.tngtech.archunit.core.importer.ImportOption;
import com.tngtech.archunit.junit.AnalyzeClasses;
import com.tngtech.archunit.junit.ArchIgnore;
import com.tngtech.archunit.junit.ArchTest;
import com.tngtech.archunit.junit.ArchTests;
import com.tngtech.archunit.lang.ArchRule;
import com.tngtech.archunit.lang.Priority;

@AnalyzeClasses(packages = "com.shop", importOptions = ImportOption.DoNotIncludeTests.class)
class ArchitectureTest {
    private static final String WEB = "..web..";

    @ArchTest
    static final ArchRule domain_does_not_know_the_web =
            noClasses().that().resideInAPackage("..domain..")
                    .should().dependOnClassesThat().resideInAnyPackage(WEB, "..data..")
                    .because("the domain is " + "the centre");

    @ArchTest
    static final ArchRule repositories = priority(Priority.HIGH).classes()
            .that().implement(OrderRepository.class).or().haveSimpleNameEndingWith("Repository")
            .should().resideInAPackage("..data..").andShould().notBePublic()
            .as("Repositories live in the data package").allowEmptyShould(true);

    @ArchTest
    static final ArchRule fieldsArePrivate = fields().that().areNotStatic()
            .and().areDeclaredInClassesThat().resideOutsideOfPackage("..dto..")
            .should().bePrivate().orShould().haveModifier(JavaModifier.PROTECTED);

    @ArchTest
    static final ArchRule tables = classes().that().areAnnotatedWith(Table.class)
            .should().onlyBeAccessed().byClassesThat(resideInAPackage("..data..").or(simpleNameEndingWith("Job")));

    @ArchTest
    static final ArchRule logging = NO_CLASSES_SHOULD_USE_JAVA_UTIL_LOGGING;

    @ArchTest
    static final ArchRule layers = layeredArchitecture().consideringOnlyDependenciesInLayers()
            .layer("Web").definedBy(WEB)
            .layer("Data").definedBy("..data..")
            .whereLayer("Web").mayNotBeAccessedByAnyLayer()
            .ignoreDependency(OrderRepository.class, Order.class);

    @ArchTest
    static final ArchRule onion = onionArchitecture()
            .domainModels("..domain..").applicationServices("..app..").adapter("web", WEB)
            .withOptionalLayers(true);

    @ArchTest
    static final ArchRule free_of_cycles = slices().matching("com.shop.(*)..").should().beFreeOfCycles();

    @ArchTest
    static final ArchRule diagram = classes().should(adhereToPlantUmlDiagram(
            ArchitectureTest.class.getResource("shop.puml"), consideringOnlyDependenciesInDiagram()));

    @ArchTest
    @ArchIgnore(reason = "not yet")
    static final ArchRule switched_off = classes().should().beTopLevelClasses();

    @ArchTest
    static final ArchTests naming = ArchTests.in(NamingRules.class);

    @ArchTest
    static final ArchRule own_predicate = classes().that(new DescribedPredicate<JavaClass>("are big") {
        @Override
        public boolean test(JavaClass input) {
            return input.getMethods().size() > 10;
        }
    }).should().bePackagePrivate();

    @ArchTest
    static void methods_are_called_what_they_do(JavaClasses classes) {
        notNamed("doIt").check(classes);
        notNamed("run\\d+(?=x)").check(classes);
    }

    private static ArchRule notNamed(String pattern) {
        return methods().should().haveNameNotMatching(pattern);
    }

    @ArchTest
    static void there_are_not_too_many(JavaClasses classes) {
        if (classes.size() > 100) {
            throw new AssertionError("too many");
        }
    }
}
