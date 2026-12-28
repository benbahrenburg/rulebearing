package io.github.benbahrenburg.rulebearing;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.IOException;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.stream.Stream;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class BinaryTest {
  private static final Platform HERE = Platform.current().get(0);

  @TempDir Path work;

  /** A platform jar for this machine whose binary is {@code content}. */
  static Path jar(Path directory, String content) throws IOException {
    Path jar = directory.resolve("platform.jar");
    try (ZipOutputStream out = new ZipOutputStream(Files.newOutputStream(jar))) {
      out.putNextEntry(new ZipEntry(HERE.resource()));
      out.write(content.getBytes(StandardCharsets.UTF_8));
      out.closeEntry();
    }
    return jar;
  }

  private Path unpack(String content) throws IOException {
    return Binary.inJar(jar(work, content), HERE, work.resolve("home"));
  }

  @Test
  void theBinaryIsCopiedOnceAndIsExecutable() throws IOException {
    Path first = unpack("one");
    assertTrue(first.startsWith(work.resolve("home").resolve(".cache/rulebearing/bin")));
    assertTrue(Files.isExecutable(first));
    assertEquals("one", Files.readString(first));
    assertEquals(first, unpack("one"));
    try (Stream<Path> files = Files.list(first.getParent())) {
      assertEquals(1, files.count());
    }
  }

  @Test
  void anotherVersionHasItsOwnCopy() throws IOException {
    assertFalse(unpack("one").equals(unpack("two")));
  }

  @Test
  void aChangedCopyIsReplaced() throws IOException {
    Path copy = unpack("one");
    Files.writeString(copy, "bad");
    assertEquals("one", Files.readString(unpack("one")));
  }

  @Test
  void withoutAHomeDirectoryATemporaryOneIsUsed() throws IOException {
    Path jar = jar(work, "one");
    Path relative = Binary.inJar(jar, HERE, Path.of("?"));
    Path blocked = Binary.inJar(jar, HERE, Files.writeString(work.resolve("file"), "x"));
    for (Path copy : new Path[] {relative, blocked}) {
      assertEquals("one", Files.readString(copy));
      Files.delete(copy);
      Files.delete(copy.getParent());
    }
  }

  @Test
  void aJarWithoutTheBinaryIsNamed() throws IOException {
    Path jar = work.resolve("empty.jar");
    try (ZipOutputStream out = new ZipOutputStream(Files.newOutputStream(jar))) {
      out.putNextEntry(new ZipEntry("other"));
      out.closeEntry();
    }
    IOException e = assertThrows(IOException.class, () -> Binary.inJar(jar, HERE));
    assertEquals(jar + " holds no " + HERE.resource(), e.getMessage());
  }

  @Test
  void theClassPathIsSearched() throws IOException {
    Path home = work.resolve("home");
    try (URLClassLoader with =
            new URLClassLoader(new URL[] {jar(work, "one").toUri().toURL()}, null);
        URLClassLoader without = new URLClassLoader(new URL[0], null)) {
      assertEquals("one", Files.readString(Binary.onClassPath(with, home).orElseThrow()));
      assertTrue(Binary.onClassPath(without).isEmpty());
    }
  }
}
