package io.github.benbahrenburg.rulebearing.junit5;

import io.github.benbahrenburg.rulebearing.Binary;
import io.github.benbahrenburg.rulebearing.Platform;
import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Optional;
import java.util.function.Predicate;

/** Finds the files and the binary a run needs. */
final class Lookup {
  private final Path start;
  private final String named;
  private final String searchPath;
  private final boolean windows;
  private final ClassLoader loader;

  Lookup(Path start, String named, String searchPath, boolean windows, ClassLoader loader) {
    this.start = start.toAbsolutePath();
    this.named = named == null ? "" : named;
    this.searchPath = searchPath == null ? "" : searchPath;
    this.windows = windows;
    this.loader = loader;
  }

  static Lookup here() {
    return new Lookup(
        Path.of(""),
        System.getenv(Binary.VARIABLE),
        System.getenv("PATH"),
        System.getProperty("os.name", "").toLowerCase(Locale.ROOT).startsWith("windows"),
        Lookup.class.getClassLoader());
  }

  Path file(String path, String what) {
    return above(path, Files::isRegularFile, what + " file");
  }

  Path directory(String path) {
    return above(path, Files::isDirectory, "directory");
  }

  private Path above(String path, Predicate<Path> exists, String what) {
    for (Path at = start; at != null; at = at.getParent()) {
      Path candidate = at.resolve(path).normalize();
      if (exists.test(candidate)) {
        return candidate;
      }
    }
    throw new RulebearingException(
        String.format(
            "The %s `%s` is not in %s or any directory above it."
                + " Fix: give a path relative to one of them, or an absolute path.",
            what, path, start));
  }

  /** The binary: the option, {@code RULEBEARING_BINARY}, the class path, then {@code PATH}. */
  Path binary(Optional<String> option) {
    if (option.isPresent()) {
      return file(option.get(), "binary");
    }
    if (!named.isBlank()) {
      return file(named, Binary.VARIABLE);
    }
    try {
      return Binary.onClassPath(loader).or(this::onPath).orElseThrow(Lookup::noBinary);
    } catch (IOException e) {
      throw new RulebearingException(
          "The binary of the platform jar cannot be copied to disk: " + e.getMessage(), e);
    }
  }

  private Optional<Path> onPath() {
    List<String> names =
        windows ? List.of("rulebearing.exe", "rulebearing.cmd") : List.of("rulebearing");
    List<Path> candidates = new ArrayList<>();
    for (String directory : searchPath.split(File.pathSeparator, -1)) {
      if (!directory.isBlank()) {
        names.forEach(name -> candidates.add(Path.of(directory, name)));
      }
    }
    return candidates.stream().filter(Files::isRegularFile).findFirst();
  }

  private static RulebearingException noBinary() {
    String classifier =
        Platform.current().stream()
            .findFirst()
            .map(Platform::classifier)
            .orElse("of your platform");
    return new RulebearingException(
        String.format(
            "No rulebearing binary for %s. Fix: add the test dependency"
                + " io.github.benbahrenburg:rulebearing with the classifier %s, put rulebearing on"
                + " PATH, or set %s to it.",
            Platform.describe(), classifier, Binary.VARIABLE));
  }
}
