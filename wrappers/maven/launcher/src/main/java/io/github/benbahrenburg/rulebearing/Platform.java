package io.github.benbahrenburg.rulebearing;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Locale;

/** The platforms a release carries a binary for, by the classifier of their jar. */
public enum Platform {
  /** Linux on x86-64 with glibc. */
  LINUX_X64("linux-x64"),
  /** Linux on x86-64 with musl, statically linked. */
  LINUX_X64_MUSL("linux-x64-musl"),
  /** Linux on arm64 with glibc. */
  LINUX_ARM64("linux-arm64"),
  /** macOS on Apple silicon. */
  MACOS_ARM64("macos-arm64"),
  /** macOS on Intel. */
  MACOS_X64("macos-x64"),
  /** Windows on x86-64. */
  WINDOWS_X64("windows-x64");

  private static final Path MUSL_LOADER = Path.of("/lib/ld-musl-x86_64.so.1");

  private final String classifier;

  Platform(String classifier) {
    this.classifier = classifier;
  }

  /**
   * The classifier of this platform's jar.
   *
   * @return for example {@code linux-x64}
   */
  public String classifier() {
    return classifier;
  }

  /**
   * Where the binary is inside this platform's jar.
   *
   * @return for example {@code rulebearing/linux-x64/rulebearing}
   */
  public String resource() {
    return "rulebearing/" + classifier + "/" + fileName();
  }

  /**
   * The binary's file name.
   *
   * @return {@code rulebearing}, or {@code rulebearing.exe} on Windows
   */
  public String fileName() {
    return this == WINDOWS_X64 ? "rulebearing.exe" : "rulebearing";
  }

  /**
   * The platforms whose binary runs on this machine, the best first.
   *
   * @return empty when no release binary runs here
   */
  public static List<Platform> current() {
    return of(
        System.getProperty("os.name", ""),
        System.getProperty("os.arch", ""),
        Files.exists(MUSL_LOADER));
  }

  /**
   * The platforms whose binary runs on a machine, the best first. The musl binary is static, so it
   * also runs where glibc is.
   *
   * @param osName the {@code os.name} system property
   * @param osArch the {@code os.arch} system property
   * @param musl whether the C library is musl
   * @return empty when no release binary runs there
   */
  static List<Platform> of(String osName, String osArch, boolean musl) {
    String os = osName.toLowerCase(Locale.ROOT);
    String arch = osArch.toLowerCase(Locale.ROOT);
    boolean x64 = arch.equals("amd64") || arch.equals("x86_64");
    boolean arm64 = arch.equals("aarch64") || arch.equals("arm64");
    if (os.startsWith("linux")) {
      if (x64) {
        return musl ? List.of(LINUX_X64_MUSL) : List.of(LINUX_X64, LINUX_X64_MUSL);
      }
      return arm64 ? List.of(LINUX_ARM64) : List.of();
    }
    if (os.startsWith("mac")) {
      if (arm64) {
        return List.of(MACOS_ARM64);
      }
      return x64 ? List.of(MACOS_X64) : List.of();
    }
    return os.startsWith("windows") && x64 ? List.of(WINDOWS_X64) : List.of();
  }

  /**
   * This machine, for an error message.
   *
   * @return for example {@code Linux amd64}
   */
  public static String describe() {
    return System.getProperty("os.name", "?") + " " + System.getProperty("os.arch", "?");
  }
}
