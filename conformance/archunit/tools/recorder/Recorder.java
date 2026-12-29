// Copyright (c) 2026 Ben Bahrenburg. MIT licence: see LICENSE.
package com.tngtech.archunit.lang;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Collections;
import java.util.List;
import java.util.Set;
import java.util.TreeSet;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.stream.Stream;

import com.tngtech.archunit.base.HasDescription;
import com.tngtech.archunit.core.domain.Dependency;
import com.tngtech.archunit.core.domain.JavaClass;
import com.tngtech.archunit.core.domain.JavaClasses;
import com.tngtech.archunit.core.domain.JavaMember;
import com.tngtech.archunit.core.domain.JavaModifier;

/**
 * Writes one JSON line for each rule ArchUnit's own tests evaluate: the test, the rule in
 * ArchUnit's words, the classes it was checked against, the objects that passed and failed, and
 * what the violations are about. {@code recorder.patch} calls it from {@code ArchRule} and
 * {@code Architectures}, and {@code conformance/archunit/scripts/port.sh} compiles and runs it;
 * nothing of it is in a rulebearing package.
 *
 * <p>Plan: docs/plans/pending/0006-java-archunit.md, Step 7.
 */
public final class Recorder {
    private Recorder() {
    }

    /** A layered or onion architecture, whose violations are dependencies. */
    public static synchronized void architecture(String kind, String description, List<String> optional, String ignored,
            String contained, JavaClasses classes, EvaluationResult result) {
        String[] at = at();
        List<String> run = new ArrayList<>();
        for (JavaClass c : classes) {
            run.add(c.getName());
        }
        Collections.sort(run);
        TreeSet<String> all = new TreeSet<>();
        result.<Object>handleViolations((objects, message) -> add(objects, all), new Object[0]);
        write("{\"test\":" + q(at[0]) + ",\"method\":" + q(at[1]) + ",\"kind\":" + q(kind) + ",\"description\":" + q(description)
                + ",\"optional\":" + l(optional) + ",\"ignored\":" + q(ignored) + ",\"contained\":" + q(contained)
                + ",\"classes\":" + l(run) + ",\"found\":" + l(all) + ",\"lines\":"
                + l(result.getFailureReport().getDetails()) + "}\n");
    }

    /** What the violating events are about: `origin > target` for a dependency, else the object. */
    private static List<String> found(ConditionEvents events) {
        TreeSet<String> all = new TreeSet<>();
        for (ConditionEvent e : events.getViolating()) {
            e.handleWith((objects, message) -> add(objects, all));
        }
        return new ArrayList<>(all);
    }

    private static void add(Collection<?> objects, Set<String> all) {
        for (Object o : objects) {
            if (o instanceof Dependency) {
                Dependency d = (Dependency) o;
                all.add(d.getOriginClass().getName() + " > " + d.getTargetClass().getName());
            } else {
                all.add(name(o));
            }
        }
    }

    /** The text of the diagram a rule names, while the test's folder still has it. */
    private static String diagram(String description) {
        Matcher m = Pattern.compile("<([^<>]+\\.puml)>").matcher(description);
        if (!m.find()) {
            return null;
        }
        try (Stream<java.nio.file.Path> all = Files.walk(Paths.get(System.getProperty("java.io.tmpdir")), 4)) {
            Path file = all.filter(p -> p.getFileName().toString().equals(m.group(1))).findFirst().orElse(null);
            return file == null ? null : new String(Files.readAllBytes(file), "UTF-8");
        } catch (IOException e) {
            throw new IllegalStateException(e);
        }
    }

    /**
     * The test class and method that called: the outermost of ArchUnit's own, or the example rule
     * that the integration tests run.
     */
    private static String[] at() {
        String test = null, method = null;
        boolean example = false;
        for (StackTraceElement e : new Throwable().getStackTrace()) {
            boolean isExample = e.getClassName().startsWith("com.tngtech.archunit.exampletest.");
            if ((isExample || !example) && e.getClassName().startsWith("com.tngtech.archunit")
                    && e.getClassName().split("\\$")[0].endsWith("Test")) {
                test = e.getClassName();
                method = e.getMethodName();
                example = isExample;
            }
        }
        return new String[] {test, method};
    }

    private static void write(String json) {
        try {
            Files.write(Paths.get(System.getProperty("recorder.out")), json.getBytes("UTF-8"), StandardOpenOption.CREATE, StandardOpenOption.APPEND);
        } catch (IOException e) {
            throw new IllegalStateException(e);
        }
    }

    /** A rule over selected objects. */
    static synchronized void record(String that, String should, String description, Priority priority, JavaClasses classes,
            Collection<?> objects, List<Object> failed, ConditionEvents events, boolean finish) {
        String[] at = at();
        String test = at[0], method = at[1];
        List<String> passed = new ArrayList<>(), bad = new ArrayList<>(), run = new ArrayList<>(), lines = new ArrayList<>(), made = new ArrayList<>();
        for (Object o : objects) {
            (failed.contains(o) ? bad : passed).add(name(o));
            // What the compiler added: a synthetic or bridge member.
            if (o instanceof JavaMember && (((JavaMember) o).getModifiers().contains(JavaModifier.SYNTHETIC)
                    || ((JavaMember) o).getModifiers().contains(JavaModifier.BRIDGE))) {
                made.add(name(o));
            }
        }
        for (JavaClass c : classes) {
            run.add(c.getName());
        }
        for (ConditionEvent e : events.getViolating()) {
            lines.addAll(e.getDescriptionLines());
        }
        Collections.sort(run);
        Collections.sort(passed);
        Collections.sort(bad);
        String json = "{\"test\":" + q(test) + ",\"method\":" + q(method) + ",\"that\":" + q(that) + ",\"should\":" + q(should)
                + ",\"description\":" + q(description) + ",\"priority\":" + q(priority.toString()) + ",\"finish\":" + finish
                + ",\"classes\":" + l(run) + ",\"pass\":" + l(passed) + ",\"fail\":" + l(bad) + ",\"made\":" + l(made) + ",\"diagram\":" + q(diagram(description)) + ",\"found\":" + l(finish || that.startsWith("slices") || that.startsWith("modules") || should.startsWith("adhere") ? found(events) : new ArrayList<>()) + ",\"lines\":" + l(lines) + "}\n";
        write(json);
    }

    private static String name(Object o) {
        if (o instanceof JavaClass) {
            return ((JavaClass) o).getName();
        }
        if (o instanceof JavaMember) {
            return ((JavaMember) o).getFullName();
        }
        return o instanceof HasDescription ? ((HasDescription) o).getDescription() : String.valueOf(o);
    }

    private static String l(Collection<String> all) {
        StringBuilder s = new StringBuilder("[");
        for (String a : all) {
            s.append(s.length() > 1 ? "," : "").append(q(a));
        }
        return s.append("]").toString();
    }

    private static String q(String s) {
        if (s == null) {
            return "null";
        }
        StringBuilder b = new StringBuilder("\"");
        for (char c : s.toCharArray()) {
            if (c == '"' || c == '\\') {
                b.append('\\').append(c);
            } else if (c < 32) {
                b.append(String.format("\\u%04x", (int) c));
            } else {
                b.append(c);
            }
        }
        return b.append('"').toString();
    }
}
