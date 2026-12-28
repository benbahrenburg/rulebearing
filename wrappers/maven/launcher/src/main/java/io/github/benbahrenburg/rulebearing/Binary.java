package io.github.benbahrenburg.rulebearing;

import java.io.IOException;
import java.io.InputStream;
import java.math.BigInteger;
import java.nio.file.AtomicMoveNotSupportedException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.Optional;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;

/**
 * The binary a platform jar carries, copied to disk so that it can run.
 *
 * <p>The copy is kept under {@code .cache/rulebearing/bin/<sha-256>/} in the user's home directory
 * and is compared with the jar's bytes before each use, so a changed copy is replaced and never
 * run. Without a usable home directory it goes to a new private temporary directory.
 */
public final class Binary {
  /** The environment variable that names a binary to run instead of the one in the jar. */
  public static final String VARIABLE = "RULEBEARING_BINARY";

  private Binary() {}

  /**
   * The binary for this machine from a platform jar on a class path.
   *
   * @param loader the class loader to look in
   * @return the binary on disk, or empty when no platform jar for this machine is there
   * @throws IOException when the binary cannot be copied to disk
   */
  public static Optional<Path> onClassPath(ClassLoader loader) throws IOException {
    return onClassPath(loader, home());
  }

  static Optional<Path> onClassPath(ClassLoader loader, Path home) throws IOException {
    for (Platform platform : Platform.current()) {
      try (InputStream resource = loader.getResourceAsStream(platform.resource())) {
        if (resource != null) {
          return Optional.of(unpack(resource.readAllBytes(), platform.fileName(), home));
        }
      }
    }
    return Optional.empty();
  }

  /**
   * The binary inside one platform jar.
   *
   * @param jar the jar
   * @param platform the platform it is for
   * @return the binary on disk
   * @throws IOException when the jar does not hold it, or it cannot be copied to disk
   */
  public static Path inJar(Path jar, Platform platform) throws IOException {
    return inJar(jar, platform, home());
  }

  static Path inJar(Path jar, Platform platform, Path home) throws IOException {
    try (ZipFile zip = new ZipFile(jar.toFile())) {
      ZipEntry entry = zip.getEntry(platform.resource());
      if (entry == null) {
        throw new IOException(jar + " holds no " + platform.resource());
      }
      try (InputStream content = zip.getInputStream(entry)) {
        return unpack(content.readAllBytes(), platform.fileName(), home);
      }
    }
  }

  private static Path home() {
    return Path.of(System.getProperty("user.home", ""));
  }

  private static Path unpack(byte[] content, String fileName, Path home) throws IOException {
    Path directory = directory(home, sha256(content));
    Path target = directory.resolve(fileName);
    if (holds(target, content)) {
      return target;
    }
    Path copy = Files.createTempFile(directory, fileName, ".tmp");
    try {
      Files.write(copy, content);
      if (!copy.toFile().setExecutable(true)) {
        throw new IOException("cannot make " + copy + " executable");
      }
      move(copy, target);
    } catch (IOException e) {
      // Windows refuses to replace a running program: another process unpacked the same bytes.
      if (!holds(target, content)) {
        throw e;
      }
    } finally {
      Files.deleteIfExists(copy);
    }
    return target;
  }

  private static Path directory(Path home, String digest) throws IOException {
    if (home.isAbsolute()) {
      Path cached = home.resolve(".cache").resolve("rulebearing").resolve("bin").resolve(digest);
      try {
        Files.createDirectories(cached);
        if (Files.isWritable(cached)) {
          return cached;
        }
      } catch (IOException e) {
        // A read-only home directory: the temporary directory below takes its place.
        return Files.createTempDirectory("rulebearing");
      }
    }
    return Files.createTempDirectory("rulebearing");
  }

  private static void move(Path from, Path to) throws IOException {
    try {
      Files.move(from, to, StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING);
    } catch (AtomicMoveNotSupportedException e) {
      Files.move(from, to, StandardCopyOption.REPLACE_EXISTING);
    }
  }

  private static boolean holds(Path file, byte[] content) throws IOException {
    return Files.isExecutable(file)
        && Files.size(file) == content.length
        && MessageDigest.isEqual(Files.readAllBytes(file), content);
  }

  private static String sha256(byte[] content) {
    try {
      byte[] digest = MessageDigest.getInstance("SHA-256").digest(content);
      return String.format("%064x", new BigInteger(1, digest));
    } catch (NoSuchAlgorithmException e) {
      throw new IllegalStateException("every Java platform has SHA-256", e);
    }
  }
}
