package io.github.benbahrenburg.rulebearing.junit5;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import io.github.benbahrenburg.rulebearing.Platform;
import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.List;
import java.util.Optional;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.condition.DisabledOnOs;
import org.junit.jupiter.api.condition.OS;
import org.junit.jupiter.api.io.TempDir;

class RulebearingRunTest {
  private static final String FIXTURE = "adapters/fixture/rulebearing.yaml";

  @TempDir Path work;

  private static String refusal(RulebearingOptions options) {
    return assertThrows(RulebearingException.class, () -> RulebearingRun.load(options))
        .getMessage();
  }

  private RulebearingOptions configured(String config) throws IOException {
    return RulebearingOptions.of(
        Files.writeString(work.resolve("rulebearing.yaml"), config).toString());
  }

  private RulebearingOptions scripted(String body) throws IOException {
    Path script = Files.writeString(work.resolve("binary"), "#!/bin/sh\n" + body + "\n");
    assertTrue(script.toFile().setExecutable(true));
    return configured("forbidden: []\n").withBinary(script.toString());
  }

  private Lookup lookup(String named, String path, boolean windows) {
    return new Lookup(work, named, path, windows, ClassLoader.getPlatformClassLoader());
  }

  @Test
  void aRunHappensOnce() {
    RulebearingOptions options = RulebearingOptions.of(FIXTURE);
    assertSame(RulebearingRun.load(options), RulebearingRun.load(options));
  }

  @Test
  void aGraphAndArgumentsArePassedOn() throws IOException {
    Path graph = work.resolve("graph.json");
    Files.writeString(
        graph,
        "{\"modules\":[{\"source\":\"a.py\",\"valid\":true,\"dependencies\":[{\"resolved\":\"b.py\","
            + "\"module\":\"b\",\"moduleSystem\":\"es6\",\"dependencyTypes\":[\"local\"],"
            + "\"coreModule\":false,\"couldNotResolve\":false,\"followable\":true,"
            + "\"matchesDoNotFollow\":false,\"circular\":false,\"dynamic\":false,"
            + "\"exoticallyRequired\":false,\"valid\":true}]},"
            + "{\"source\":\"b.py\",\"valid\":true,\"dependencies\":[]}],"
            + "\"summary\":{\"violations\":[],\"error\":0,\"warn\":0,\"info\":0,"
            + "\"totalCruised\":2,\"optionsUsed\":{}}}");
    RulebearingOptions options =
        configured(
                "forbidden:\n  - name: a-not-to-b\n    severity: error\n    fix: Move it.\n"
                    + "    from: { path: a }\n    to: { path: b }\n"
                    + "  - name: dead\n    severity: error\n"
                    + "    from: { path: nowhere }\n    to: {}\n")
            .withGraph(graph.toString())
            .withDirectory(work.toString())
            .withArguments("--liveness", "warn");
    List<RuleResult> results = RulebearingRun.load(options);
    assertTrue(results.get(0).message().orElseThrow().startsWith("Move it.\n"));
    assertTrue(results.get(1).message().isEmpty());
    assertTrue(results.get(1).output().startsWith("warning: rule `dead` is vacuous"));
  }

  @Test
  void aMissingFileIsNamed() {
    assertTrue(refusal(RulebearingOptions.of("no-such.yaml")).contains("`no-such.yaml`"));
    RulebearingOptions options = RulebearingOptions.of(FIXTURE);
    assertTrue(refusal(options.withGraph("no-graph.json")).contains("graph file"));
    assertTrue(refusal(options.withDirectory("no-dir")).contains("directory `no-dir`"));
    assertTrue(refusal(options.withBinary("no-binary")).contains("binary file `no-binary`"));
  }

  @Test
  void anInvalidConfigurationIsNotAPass() throws IOException {
    assertTrue(refusal(configured("forbidden: 12\n")).contains("invalid (exit 3)"));
  }

  @Test
  void aRunThatFoundNothingToReadIsNotAPass() throws IOException {
    assertTrue(refusal(configured("forbidden: []\n")).contains("cannot be trusted (exit 2)"));
  }

  @Test
  @DisabledOnOs(OS.WINDOWS)
  void aBinaryThatMisbehavesIsNotAPass() throws IOException {
    assertTrue(refusal(scripted("echo broken >&2; exit 5")).contains("exited 5"));
    assertTrue(refusal(scripted("true").withArguments("1")).contains("not print a junit report"));
    String passing = "echo '<testsuites><testcase name=\"a\" classname=\"b\"/></testsuites>'";
    assertTrue(refusal(scripted(passing + "; exit 2").withArguments("2")).contains("trusted"));
    RulebearingOptions slow = scripted("exec sleep 30").withArguments("3");
    assertTrue(refusal(slow.withTimeout(Duration.ofMillis(200))).contains("did not finish"));
    Path text = Files.writeString(work.resolve("text"), "x");
    assertTrue(refusal(slow.withBinary(text.toString())).contains("Cannot start"));
  }

  @Test
  void aDoctypeIsRefused() {
    String xml = "<!DOCTYPE x [<!ENTITY e SYSTEM \"file:///etc/passwd\">]><x>&e;</x>";
    assertThrows(
        RulebearingException.class, () -> Report.read(xml.getBytes(StandardCharsets.UTF_8)));
  }

  @Test
  void theBinaryIsLookedUpInOrder() throws IOException {
    Path first = Files.createDirectories(work.resolve("first"));
    Path second = Files.createDirectories(work.resolve("second"));
    Path onPath = Files.writeString(second.resolve("rulebearing"), "x");
    String path = first + File.pathSeparator + File.pathSeparator + second;

    assertEquals(onPath, lookup(null, path, false).binary(Optional.empty()));
    Path named = Files.writeString(work.resolve("named"), "x");
    Lookup both = lookup(named.toString(), path, false);
    assertEquals(named, both.binary(Optional.empty()));
    assertEquals(onPath, both.binary(Optional.of("second/rulebearing")));

    // Windows cannot start npm's extensionless script.
    Path shim = Files.writeString(second.resolve("rulebearing.cmd"), "x");
    assertEquals(shim, lookup("", path, true).binary(Optional.empty()));
  }

  @Test
  void withoutABinaryTheFixIsNamed() {
    RulebearingException e =
        assertThrows(
            RulebearingException.class, () -> lookup(null, null, false).binary(Optional.empty()));
    String classifier = Platform.current().get(0).classifier();
    assertTrue(e.getMessage().contains("classifier " + classifier), e.getMessage());
    assertFalse(e.getMessage().contains("null"));
  }
}
