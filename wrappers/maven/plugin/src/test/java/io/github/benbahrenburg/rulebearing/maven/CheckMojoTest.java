package io.github.benbahrenburg.rulebearing.maven;

import static org.junit.jupiter.api.Assertions.assertDoesNotThrow;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import io.github.benbahrenburg.rulebearing.Platform;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.io.PrintStream;
import java.lang.reflect.Proxy;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;
import org.apache.maven.plugin.MojoExecutionException;
import org.apache.maven.plugin.MojoFailureException;
import org.eclipse.aether.RepositorySystem;
import org.eclipse.aether.resolution.ArtifactRequest;
import org.eclipse.aether.resolution.ArtifactResolutionException;
import org.eclipse.aether.resolution.ArtifactResult;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.condition.DisabledOnOs;
import org.junit.jupiter.api.condition.OS;
import org.junit.jupiter.api.io.TempDir;

@DisabledOnOs(value = OS.WINDOWS, disabledReason = "the stand-in binaries are shell scripts")
class CheckMojoTest {
  private final List<String> asked = new ArrayList<>();

  @TempDir Path work;

  private File script(String body) throws IOException {
    Path script = Files.writeString(work.resolve("binary"), "#!/bin/sh\n" + body + "\n");
    assertTrue(script.toFile().setExecutable(true));
    return script.toFile();
  }

  /** A resolver that answers every request with one jar, or fails when there is none. */
  private RepositorySystem resolver(Path jar) {
    return (RepositorySystem)
        Proxy.newProxyInstance(
            getClass().getClassLoader(),
            new Class<?>[] {RepositorySystem.class},
            (proxy, method, args) -> {
              ArtifactRequest request = (ArtifactRequest) args[1];
              asked.add(request.getArtifact().toString());
              ArtifactResult result = new ArtifactResult(request);
              if (jar == null) {
                throw new ArtifactResolutionException(List.of(result), "not there");
              }
              return result.setArtifact(request.getArtifact().setFile(jar.toFile()));
            });
  }

  private CheckMojo mojo(File binary, boolean skip) {
    CheckMojo mojo = new CheckMojo(resolver(null));
    mojo.configure(new File("rules.yaml"), List.of("--info", "a b"), work.toFile(), binary, skip);
    return mojo;
  }

  @Test
  void theConfigurationAndTheArgumentsArePassedOn() throws Exception {
    mojo(script("printf '%s|' \"$@\" > seen"), false).execute();
    assertEquals("cruise|--config|rules.yaml|--info|a b|", Files.readString(work.resolve("seen")));
  }

  @Test
  void anyOtherExitFailsTheBuild() throws IOException {
    CheckMojo mojo = mojo(script("exit 2"), false);
    MojoFailureException e = assertThrows(MojoFailureException.class, mojo::execute);
    assertTrue(e.getMessage().startsWith("rulebearing exited 2;"));
  }

  @Test
  void aSkippedCheckRunsNothing() {
    assertDoesNotThrow(() -> mojo(new File("/nowhere"), true).execute());
  }

  @Test
  void aBinaryThatIsNotThereIsNamed() {
    CheckMojo mojo = mojo(new File("/nowhere"), false);
    MojoExecutionException e = assertThrows(MojoExecutionException.class, mojo::execute);
    assertTrue(e.getMessage().contains("/nowhere"));
  }

  @Test
  void whatTheBinaryPrintsIsPrintedAsItIs() throws Exception {
    ByteArrayOutputStream out = new ByteArrayOutputStream();
    ByteArrayOutputStream err = new ByteArrayOutputStream();
    File program = script("printf 'a\\n\\303\\251'; printf 'b' >&2; exit 4");
    int exit =
        CheckMojo.run(
            List.of(program.toString()),
            work.toFile(),
            new PrintStream(out, false, StandardCharsets.UTF_8),
            new PrintStream(err, false, StandardCharsets.UTF_8));
    assertEquals(4, exit);
    assertEquals("a\né", out.toString(StandardCharsets.UTF_8));
    assertEquals("b", err.toString(StandardCharsets.UTF_8));
  }

  @Test
  void aProgramThatCannotStartIsReported() {
    List<String> command = List.of(work.resolve("absent").toString());
    assertThrows(
        MojoExecutionException.class,
        () -> CheckMojo.run(command, work.toFile(), System.out, System.err));
  }

  @Test
  void theBinaryIsThePlatformJarOfThePluginsVersion() throws Exception {
    Platform here = Platform.current().get(0);
    Path jar = work.resolve("platform.jar");
    try (ZipOutputStream zip = new ZipOutputStream(Files.newOutputStream(jar))) {
      zip.putNextEntry(new ZipEntry(here.resource()));
      zip.write("#!/bin/sh\nprintf '%s|' \"$@\" > seen\n".getBytes(StandardCharsets.UTF_8));
      zip.closeEntry();
    }
    CheckMojo mojo = new CheckMojo(resolver(jar));
    mojo.configure(null, List.of(), work.toFile(), null, false);
    mojo.resolveFrom("1.2.3", null, List.of());
    mojo.execute();
    assertEquals("cruise|", Files.readString(work.resolve("seen")));
    assertEquals(
        List.of("io.github.benbahrenburg:rulebearing:jar:" + here.classifier() + ":1.2.3"), asked);
  }

  @Test
  void aJarThatCannotBeResolvedIsReported() {
    CheckMojo mojo = new CheckMojo(resolver(null));
    mojo.configure(null, List.of(), work.toFile(), null, false);
    mojo.resolveFrom("1.2.3", null, List.of());
    MojoExecutionException e = assertThrows(MojoExecutionException.class, mojo::execute);
    assertTrue(e.getMessage().contains("not there"), e.getMessage());
  }
}
