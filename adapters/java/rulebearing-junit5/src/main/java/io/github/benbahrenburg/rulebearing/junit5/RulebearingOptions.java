package io.github.benbahrenburg.rulebearing.junit5;

import java.time.Duration;
import java.util.List;
import java.util.Optional;

/**
 * What to run. A relative path is looked up in the working directory of the test run and then in
 * each directory above it, so {@code rulebearing.yaml} finds the file at the root of the repository
 * from any module below it.
 */
public final class RulebearingOptions {
  private final String config;
  private final String graph;
  private final String binary;
  private final String directory;
  private final List<String> arguments;
  private final Duration timeout;

  private RulebearingOptions(
      String config,
      String graph,
      String binary,
      String directory,
      List<String> arguments,
      Duration timeout) {
    this.config = config;
    this.graph = graph;
    this.binary = binary;
    this.directory = directory;
    this.arguments = List.copyOf(arguments);
    this.timeout = timeout;
  }

  /**
   * Runs a configuration in its own directory.
   *
   * @param config the configuration file ({@code --config})
   * @return the options
   */
  public static RulebearingOptions of(String config) {
    return new RulebearingOptions(config, "", "", "", List.of(), Duration.ofMinutes(10));
  }

  /**
   * Evaluates the rules over a graph document instead of extracting one ({@code --graph}).
   *
   * @param path the graph document
   * @return a copy with it
   */
  public RulebearingOptions withGraph(String path) {
    return new RulebearingOptions(config, path, binary, directory, arguments, timeout);
  }

  /**
   * Runs this binary, in place of {@code RULEBEARING_BINARY}, the platform jar on the class path
   * and {@code rulebearing} on {@code PATH}, which are otherwise tried in that order.
   *
   * @param path the binary
   * @return a copy with it
   */
  public RulebearingOptions withBinary(String path) {
    return new RulebearingOptions(config, graph, path, directory, arguments, timeout);
  }

  /**
   * Runs in this directory and not in the configuration's.
   *
   * @param path the directory
   * @return a copy with it
   */
  public RulebearingOptions withDirectory(String path) {
    return new RulebearingOptions(config, graph, binary, path, arguments, timeout);
  }

  /**
   * Passes more arguments to {@code cruise}, such as the directories to cruise.
   *
   * @param more the arguments
   * @return a copy with them
   */
  public RulebearingOptions withArguments(String... more) {
    return new RulebearingOptions(config, graph, binary, directory, List.of(more), timeout);
  }

  /**
   * Stops the run after this long; ten minutes unless set.
   *
   * @param limit how long the run may take
   * @return a copy with it
   */
  public RulebearingOptions withTimeout(Duration limit) {
    return new RulebearingOptions(config, graph, binary, directory, arguments, limit);
  }

  String config() {
    return config;
  }

  Optional<String> graph() {
    return given(graph);
  }

  Optional<String> binary() {
    return given(binary);
  }

  Optional<String> directory() {
    return given(directory);
  }

  List<String> arguments() {
    return arguments;
  }

  Duration timeout() {
    return timeout;
  }

  private static Optional<String> given(String value) {
    return Optional.of(value).filter(v -> !v.isBlank());
  }
}
