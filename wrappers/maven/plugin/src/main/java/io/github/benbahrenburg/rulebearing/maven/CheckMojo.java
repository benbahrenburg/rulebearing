package io.github.benbahrenburg.rulebearing.maven;

import io.github.benbahrenburg.rulebearing.Binary;
import io.github.benbahrenburg.rulebearing.Platform;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.PrintStream;
import java.io.UncheckedIOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CompletableFuture;
import javax.inject.Inject;
import org.apache.maven.plugin.AbstractMojo;
import org.apache.maven.plugin.MojoExecutionException;
import org.apache.maven.plugin.MojoFailureException;
import org.apache.maven.plugins.annotations.LifecyclePhase;
import org.apache.maven.plugins.annotations.Mojo;
import org.apache.maven.plugins.annotations.Parameter;
import org.eclipse.aether.RepositorySystem;
import org.eclipse.aether.RepositorySystemSession;
import org.eclipse.aether.artifact.DefaultArtifact;
import org.eclipse.aether.repository.RemoteRepository;
import org.eclipse.aether.resolution.ArtifactRequest;
import org.eclipse.aether.resolution.ArtifactResolutionException;

/**
 * Checks the architecture rules: runs {@code rulebearing cruise} and fails the build when it exits
 * with anything but 0.
 *
 * <p>The binary is the platform jar {@code io.github.benbahrenburg:rulebearing} of the plugin's own
 * version, resolved from the repositories the build takes its plugins from.
 */
@Mojo(
    name = "check",
    defaultPhase = LifecyclePhase.VERIFY,
    aggregator = true,
    threadSafe = true,
    requiresProject = false)
public class CheckMojo extends AbstractMojo {
  /** The configuration file. Rulebearing looks for one in the working directory when unset. */
  @Parameter(property = "rulebearing.config")
  private File config;

  /** More arguments for {@code cruise}, such as {@code --output-type}, {@code github}. */
  @Parameter(property = "rulebearing.arguments")
  private List<String> arguments = new ArrayList<>();

  /** Where to run: the directory of the project, unless set. */
  @Parameter(
      property = "rulebearing.workingDirectory",
      defaultValue = "${project.basedir}",
      required = true)
  private File workingDirectory;

  /** A binary to run in place of the platform jar's; RULEBEARING_BINARY names one too. */
  @Parameter(property = "rulebearing.binary", defaultValue = "${env.RULEBEARING_BINARY}")
  private File binary;

  /** Skips the check. */
  @Parameter(property = "rulebearing.skip", defaultValue = "false")
  private boolean skip;

  @Parameter(defaultValue = "${plugin.version}", readonly = true, required = true)
  private String version;

  @Parameter(defaultValue = "${repositorySystemSession}", readonly = true, required = true)
  private RepositorySystemSession session;

  @Parameter(defaultValue = "${project.remotePluginRepositories}", readonly = true, required = true)
  private List<RemoteRepository> repositories;

  private final RepositorySystem resolver;

  /**
   * Creates the goal.
   *
   * @param resolver Maven's artifact resolver
   */
  @Inject
  public CheckMojo(RepositorySystem resolver) {
    this.resolver = resolver;
  }

  @Override
  public void execute() throws MojoExecutionException, MojoFailureException {
    if (skip) {
      getLog().info("rulebearing.skip is set: the architecture rules are not checked");
      return;
    }
    List<String> command = new ArrayList<>();
    command.add(program().toString());
    command.add("cruise");
    if (config != null) {
      command.add("--config");
      command.add(config.toString());
    }
    command.addAll(arguments);
    int exit = run(command, workingDirectory, System.out, System.err);
    if (exit != 0) {
      throw new MojoFailureException(
          "rulebearing exited "
              + exit
              + "; its report is above. The exit codes are explained at"
              + " https://github.com/benbahrenburg/rulebearing/blob/main/docs/cli.md");
    }
  }

  private Path program() throws MojoExecutionException {
    if (binary != null) {
      if (!Files.isRegularFile(binary.toPath())) {
        throw new MojoExecutionException(
            "The rulebearing binary " + binary + " is not a file. Fix: correct rulebearing.binary");
      }
      return binary.toPath();
    }
    List<Platform> platforms = Platform.current();
    if (platforms.isEmpty()) {
      throw new MojoExecutionException(
          "No release binary runs on "
              + Platform.describe()
              + ". Fix: build one with `cargo build --release -p rb-cli` and set"
              + " rulebearing.binary to it");
    }
    Platform platform = platforms.get(0);
    var artifact =
        new DefaultArtifact(
            "io.github.benbahrenburg", "rulebearing", platform.classifier(), "jar", version);
    try {
      var found =
          resolver.resolveArtifact(session, new ArtifactRequest(artifact, repositories, null));
      return Binary.inJar(found.getArtifact().getFile().toPath(), platform);
    } catch (ArtifactResolutionException | IOException e) {
      throw new MojoExecutionException(
          "Cannot get the rulebearing binary for this platform: " + e.getMessage(), e);
    }
  }

  /** Runs a command, copying what it prints as it is. */
  static int run(List<String> command, File directory, PrintStream out, PrintStream err)
      throws MojoExecutionException {
    try {
      Process process = new ProcessBuilder(command).directory(directory).start();
      process.getOutputStream().close();
      var printed = CompletableFuture.runAsync(() -> copy(process.getInputStream(), out));
      var reported = CompletableFuture.runAsync(() -> copy(process.getErrorStream(), err));
      int exit;
      try {
        exit = process.waitFor();
      } catch (InterruptedException e) {
        process.destroy();
        Thread.currentThread().interrupt();
        throw new MojoExecutionException("Interrupted while rulebearing ran", e);
      }
      CompletableFuture.allOf(printed, reported).join();
      return exit;
    } catch (IOException e) {
      throw new MojoExecutionException("Cannot start rulebearing: " + e.getMessage(), e);
    }
  }

  private static void copy(InputStream from, PrintStream to) {
    try (from) {
      from.transferTo(to);
      to.flush();
    } catch (IOException e) {
      throw new UncheckedIOException(e);
    }
  }

  void configure(File settings, List<String> more, File directory, File program, boolean skipped) {
    this.config = settings;
    this.arguments = List.copyOf(more);
    this.workingDirectory = directory;
    this.binary = program;
    this.skip = skipped;
  }

  void resolveFrom(
      String release, RepositorySystemSession repositorySession, List<RemoteRepository> remotes) {
    this.version = release;
    this.session = repositorySession;
    this.repositories = List.copyOf(remotes);
  }
}
