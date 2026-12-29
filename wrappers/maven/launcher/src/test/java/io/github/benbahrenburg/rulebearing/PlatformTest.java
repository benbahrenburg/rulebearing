package io.github.benbahrenburg.rulebearing;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.Arrays;
import java.util.List;
import java.util.stream.Collectors;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.CsvSource;

class PlatformTest {
  @ParameterizedTest
  @CsvSource({
    "Linux, amd64, false, linux-x64 linux-x64-musl",
    "Linux, x86_64, true, linux-x64-musl",
    "Linux, aarch64, false, linux-arm64",
    "Linux, riscv64, false, ''",
    "Mac OS X, aarch64, false, macos-arm64",
    "Mac OS X, x86_64, false, macos-x64",
    "Mac OS X, ppc, false, ''",
    "Windows 11, amd64, false, windows-x64",
    "Windows 11, aarch64, false, ''",
    "FreeBSD, amd64, false, ''",
  })
  void everyMachineHasItsJars(String os, String arch, boolean musl, String classifiers) {
    String found =
        Platform.of(os, arch, musl).stream()
            .map(Platform::classifier)
            .collect(Collectors.joining(" "));
    assertEquals(classifiers, found);
  }

  @Test
  void theClassifiersAreThePublishedOnes() {
    assertEquals(
        List.of(
            "linux-x64",
            "linux-x64-musl",
            "linux-arm64",
            "macos-arm64",
            "macos-x64",
            "windows-x64"),
        Arrays.stream(Platform.values()).map(Platform::classifier).collect(Collectors.toList()));
  }

  @Test
  void onlyWindowsHasAnExtension() {
    assertEquals("rulebearing/linux-x64/rulebearing", Platform.LINUX_X64.resource());
    assertEquals("rulebearing/windows-x64/rulebearing.exe", Platform.WINDOWS_X64.resource());
  }

  @Test
  void thisMachineIsDescribed() {
    assertTrue(Platform.describe().contains(System.getProperty("os.arch")));
  }
}
