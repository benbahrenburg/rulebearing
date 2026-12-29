package io.github.benbahrenburg.rulebearing;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.PrintStream;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.condition.DisabledOnOs;
import org.junit.jupiter.api.condition.OS;
import org.junit.jupiter.api.io.TempDir;

class MainTest {
  private final ByteArrayOutputStream err = new ByteArrayOutputStream();

  @TempDir Path work;

  private int run(String named, String... args) throws IOException {
    try (URLClassLoader empty = new URLClassLoader(new URL[0], null)) {
      return Main.run(named, empty, args, new PrintStream(err, true, StandardCharsets.UTF_8));
    }
  }

  @Test
  @DisabledOnOs(OS.WINDOWS)
  void theArgumentsAndTheExitCodePassThrough() throws IOException {
    Path seen = work.resolve("seen");
    Path script = work.resolve("binary");
    Files.writeString(script, "#!/bin/sh\nprintf '%s|' \"$@\" > '" + seen + "'\nexit 7\n");
    assertTrue(script.toFile().setExecutable(true));
    assertEquals(7, run(script.toString(), "cruise", "a b", ""));
    assertEquals("cruise|a b||", Files.readString(seen));
  }

  @Test
  void aNamedBinaryThatIsNotThereIsReported() throws IOException {
    assertEquals(Main.CANNOT_RUN, run("/nowhere/rulebearing"));
    assertTrue(err.toString(StandardCharsets.UTF_8).contains("/nowhere/rulebearing"));
  }

  @Test
  void aMissingPlatformJarIsNamed() throws IOException {
    assertEquals(Main.CANNOT_RUN, run(" "));
    assertTrue(
        err.toString(StandardCharsets.UTF_8)
            .contains("classifier " + Platform.current().get(0).classifier()));
  }

  @Test
  @DisabledOnOs(OS.WINDOWS)
  void aFileThatIsNotAProgramIsReported() throws IOException {
    Path text = Files.writeString(work.resolve("text"), "not a program");
    assertEquals(Main.CANNOT_RUN, run(text.toString()));
    assertTrue(err.toString(StandardCharsets.UTF_8).contains("cannot start the binary"));
  }
}
