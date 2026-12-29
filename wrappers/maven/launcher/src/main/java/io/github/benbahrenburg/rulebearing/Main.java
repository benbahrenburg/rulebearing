package io.github.benbahrenburg.rulebearing;

import java.io.IOException;
import java.io.PrintStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Optional;

/** Runs the binary with the arguments untouched and exits with its code. */
public final class Main {
  /** The code of a run that cannot be trusted (docs/adr/0008-exit-code-contract.md). */
  static final int CANNOT_RUN = 2;

  private Main() {}

  /**
   * Runs {@code rulebearing} with {@code args}.
   *
   * @param args the binary's arguments
   */
  public static void main(String[] args) {
    ClassLoader loader = Main.class.getClassLoader();
    System.exit(run(System.getenv(Binary.VARIABLE), loader, args, System.err));
  }

  static int run(String named, ClassLoader loader, String[] args, PrintStream err) {
    try {
      Optional<Path> binary = locate(named, loader);
      if (binary.isEmpty()) {
        err.println(missing(named));
        return CANNOT_RUN;
      }
      List<String> command = new ArrayList<>();
      command.add(binary.get().toString());
      command.addAll(List.of(args));
      Process process = new ProcessBuilder(command).inheritIO().start();
      Runtime.getRuntime().addShutdownHook(new Thread(process::destroy));
      return process.waitFor();
    } catch (IOException e) {
      err.println("rulebearing: cannot start the binary: " + e.getMessage());
      return CANNOT_RUN;
    } catch (InterruptedException e) {
      Thread.currentThread().interrupt();
      return CANNOT_RUN;
    }
  }

  private static Optional<Path> locate(String named, ClassLoader loader) throws IOException {
    if (named == null || named.isBlank()) {
      return Binary.onClassPath(loader);
    }
    return Optional.of(Path.of(named)).filter(Files::isRegularFile);
  }

  private static String missing(String named) {
    if (named != null && !named.isBlank()) {
      return "rulebearing: " + Binary.VARIABLE + " names " + named + ", which is not a file.";
    }
    List<Platform> platforms = Platform.current();
    if (platforms.isEmpty()) {
      return "rulebearing: no release binary runs on "
          + Platform.describe()
          + ". Fix: build one with `cargo build --release -p rb-cli` and set "
          + Binary.VARIABLE
          + " to it.";
    }
    return "rulebearing: no binary for "
        + Platform.describe()
        + " on the class path. Fix: add the jar io.github.benbahrenburg:rulebearing with the"
        + " classifier "
        + platforms.get(0).classifier()
        + ", or set "
        + Binary.VARIABLE
        + " to a binary.";
  }
}
