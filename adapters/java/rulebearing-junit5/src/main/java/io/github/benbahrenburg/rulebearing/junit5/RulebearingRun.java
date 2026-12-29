package io.github.benbahrenburg.rulebearing.junit5;

import java.io.IOException;
import java.io.InputStream;
import java.io.UncheckedIOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Path;
import java.time.Duration;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.TimeUnit;

/**
 * Runs the binary once for each distinct command of a test run and reads its test cases.
 *
 * <p>{@code -T junit} exits 0 whatever the rules found, 2 when the run cannot be trusted and 3 for
 * an invalid configuration. An exit 2 whose cause a test case carries, such as a vacuous rule,
 * fails that test; any other exit is a {@link RulebearingException}
 * (docs/adr/0008-exit-code-contract.md).
 */
public final class RulebearingRun {
  private static final Map<List<String>, List<RuleResult>> RUNS = new ConcurrentHashMap<>();
  private static final int UNTRUSTED = 2;
  private static final int INVALID_CONFIGURATION = 3;

  private RulebearingRun() {}

  /**
   * The rules of a run.
   *
   * @param options what to run
   * @return one result per rule, in the order of the {@code junit} report
   * @throws RulebearingException when the binary cannot be run or its run cannot be trusted
   */
  public static List<RuleResult> load(RulebearingOptions options) {
    return load(options, Lookup.here());
  }

  static List<RuleResult> load(RulebearingOptions options, Lookup lookup) {
    Path config = lookup.file(options.config(), "configuration");
    Path directory = options.directory().map(lookup::directory).orElseGet(config::getParent);
    List<String> command = new ArrayList<>();
    command.add(lookup.binary(options.binary()).toString());
    command.addAll(List.of("cruise", "--config", config.toString()));
    // --output-to -: options.outputTo of the configuration must not take the report.
    command.addAll(List.of("--output-type", "junit", "--output-to", "-", "--no-progress"));
    options
        .graph()
        .ifPresent(g -> command.addAll(List.of("--graph", lookup.file(g, "graph").toString())));
    command.addAll(options.arguments());

    List<String> key = new ArrayList<>(command);
    key.add(directory.toString());
    return RUNS.computeIfAbsent(key, k -> run(command, directory, options.timeout()));
  }

  private static List<RuleResult> run(List<String> command, Path directory, Duration timeout) {
    String shown = "`" + String.join(" ", command) + "` in " + directory;
    Finished finished = execute(command, directory, timeout, shown);
    String reason = finished.err.strip();
    if (finished.exit == INVALID_CONFIGURATION) {
      throw new RulebearingException(
          "The configuration is invalid (exit 3) for " + shown + ":\n" + reason);
    }
    if (finished.exit != 0 && finished.exit != UNTRUSTED) {
      throw new RulebearingException(
          "Rulebearing exited " + finished.exit + " for " + shown + ":\n" + reason);
    }
    if (finished.exit == UNTRUSTED && finished.out.length == 0) {
      throw untrusted(shown, reason);
    }
    List<RuleResult> results = Report.read(finished.out);
    if (finished.exit == UNTRUSTED && results.stream().allMatch(r -> r.message().isEmpty())) {
      throw untrusted(shown, reason);
    }
    return results;
  }

  private static RulebearingException untrusted(String shown, String reason) {
    return new RulebearingException(
        "The run cannot be trusted (exit 2) for " + shown + ":\n" + reason);
  }

  private static Finished execute(
      List<String> command, Path directory, Duration timeout, String shown) {
    Process process;
    try {
      process = new ProcessBuilder(command).directory(directory.toFile()).start();
      process.getOutputStream().close();
    } catch (IOException e) {
      throw new RulebearingException("Cannot start " + shown + ": " + e.getMessage(), e);
    }
    var out = CompletableFuture.supplyAsync(() -> drain(process.getInputStream()));
    var err = CompletableFuture.supplyAsync(() -> drain(process.getErrorStream()));
    try {
      if (!process.waitFor(timeout.toMillis(), TimeUnit.MILLISECONDS)) {
        process.destroyForcibly();
        throw new RulebearingException(
            "Rulebearing did not finish within " + timeout + " for " + shown);
      }
    } catch (InterruptedException e) {
      process.destroyForcibly();
      Thread.currentThread().interrupt();
      throw new RulebearingException("Interrupted while running " + shown, e);
    }
    return new Finished(
        process.exitValue(), out.join(), new String(err.join(), StandardCharsets.UTF_8));
  }

  private static byte[] drain(InputStream stream) {
    try (stream) {
      return stream.readAllBytes();
    } catch (IOException e) {
      throw new UncheckedIOException(e);
    }
  }

  private static final class Finished {
    private final int exit;
    private final byte[] out;
    private final String err;

    private Finished(int exit, byte[] out, String err) {
      this.exit = exit;
      this.out = out;
      this.err = err;
    }
  }
}
