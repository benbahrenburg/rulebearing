#!/usr/bin/env bash
# The Maven smoke test: a Java project that has only the packed files and an empty local repository
# runs its architecture rules through rulebearing-maven-plugin and rulebearing-junit5, fails on a
# broken rule and passes once it is kept; the launcher prints the version and passes exit codes on
# (docs/plans/pending/0006-java-archunit.md, Step 10). Writes nothing outside a temporary directory,
# apart from the launcher's own copy of the binary, which goes to a temporary home directory.
#
# Usage: wrappers/maven/smoke.sh [--repository <dir> --version <version>]
#   RULEBEARING_BINARY  the binary to pack; default target/release/rulebearing, built when absent.
#   --repository        install what pack.sh wrote there, instead of packing here.
# Needs JAVA_HOME at JDK 21 or later to pack, 11 or later with --repository.
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
root="$(cd "$here/../.." && pwd -P)"
repository="" version=""
while [ $# -gt 0 ]; do
  case "$1" in
    --repository) repository="$(cd "${2:?}" && pwd -P)"; shift 2 ;;
    --version) version="${2:?}"; shift 2 ;;
    *) echo "smoke.sh: unknown argument $1" >&2; exit 2 ;;
  esac
done
if [ -n "$repository" ] && [ -z "$version" ]; then
  echo "smoke.sh: --repository needs --version" >&2
  exit 2
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
if [ -z "$repository" ]; then
  binary="${RULEBEARING_BINARY:-$root/target/release/rulebearing}"
  [ -f "$binary" ] || binary="$binary.exe"
  if [ ! -f "$binary" ]; then
    cargo build --release --locked -p rb-cli --manifest-path "$root/Cargo.toml"
    binary="$root/target/release/rulebearing"
    [ -f "$binary" ] || binary="$binary.exe"
  fi
  version="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml")"
  repository="$("$here/pack.sh" --binary "$binary" "$version" "$work/repository")"
fi
# The packages must find the binary themselves.
unset RULEBEARING_BINARY

native() { if command -v cygpath >/dev/null; then cygpath -m "$1"; else printf '%s\n' "$1"; fi; }
url="file://$(native "$repository" | sed 's|^\([A-Za-z]:\)|/\1|')"
home="$(native "$work/home")"
mkdir -p "$work/home"
separator=:
case "$(uname -s)" in MINGW* | MSYS* | CYGWIN*) separator=';' ;; esac
jars="$repository/io/github/benbahrenburg/rulebearing/$version"

# The platform jars whose names this machine answers to: one packed here, all six in a release.
case "$(uname -s)-$(uname -m)" in
  Darwin-arm64) classifier=macos-arm64 ;;
  Darwin-*) classifier=macos-x64 ;;
  Linux-aarch64 | Linux-arm64) classifier=linux-arm64 ;;
  Linux-*) if [ -e /lib/ld-musl-x86_64.so.1 ]; then classifier=linux-x64-musl; else classifier=linux-x64; fi ;;
  *) classifier=windows-x64 ;;
esac
launcher() {
  "$JAVA_HOME/bin/java" "-Duser.home=$home" \
    -cp "$(native "$jars/rulebearing-$version.jar")$separator$(native "$jars/rulebearing-$version-$classifier.jar")" \
    io.github.benbahrenburg.rulebearing.Main "$@"
}
# Central publishes these for good, and Maven adds a module's path to an inherited URL unless told.
for pom in "$repository"/io/github/benbahrenburg/*/"$version"/*.pom; do
  if ! grep -q "<url>https://github.com/benbahrenburg/rulebearing</url>" "$pom"; then
    echo "smoke.sh: $pom does not name the repository" >&2
    exit 1
  fi
done
printed="$(launcher --version)"
if [ "$printed" != "rulebearing $version" ]; then
  echo "smoke.sh: expected \"rulebearing $version\" from the launcher, got \"$printed\"" >&2
  exit 1
fi
code=0
launcher no-such-subcommand >/dev/null 2>&1 || code=$?
if [ "$code" -eq 0 ]; then
  echo "smoke.sh: an unknown subcommand exited $code through the launcher" >&2
  exit 1
fi

project="$work/shop"
mkdir -p "$project/src/main/java/shop/web" "$project/src/main/java/shop/db" "$project/src/test/java/shop"
cat > "$project/pom.xml" <<POM
<project xmlns="http://maven.apache.org/POM/4.0.0">
  <modelVersion>4.0.0</modelVersion>
  <groupId>shop</groupId>
  <artifactId>shop</artifactId>
  <version>1</version>
  <properties>
    <maven.compiler.release>11</maven.compiler.release>
    <project.build.sourceEncoding>UTF-8</project.build.sourceEncoding>
  </properties>
  <repositories><repository><id>packed</id><url>$url</url></repository></repositories>
  <pluginRepositories><pluginRepository><id>packed</id><url>$url</url></pluginRepository></pluginRepositories>
  <dependencies>
    <dependency><groupId>org.junit.jupiter</groupId><artifactId>junit-jupiter</artifactId><version>5.14.5</version><scope>test</scope></dependency>
    <dependency><groupId>io.github.benbahrenburg</groupId><artifactId>rulebearing-junit5</artifactId><version>$version</version><scope>test</scope></dependency>
    <dependency><groupId>io.github.benbahrenburg</groupId><artifactId>rulebearing</artifactId><version>$version</version><classifier>$classifier</classifier><scope>test</scope></dependency>
  </dependencies>
  <build><plugins>
    <plugin><artifactId>maven-compiler-plugin</artifactId><version>3.16.0</version></plugin>
    <plugin><artifactId>maven-surefire-plugin</artifactId><version>3.7.0</version></plugin>
    <plugin>
      <groupId>io.github.benbahrenburg</groupId><artifactId>rulebearing-maven-plugin</artifactId><version>$version</version>
      <executions><execution><goals><goal>check</goal></goals></execution></executions>
    </plugin>
  </plugins></build>
</project>
POM
cat > "$project/rulebearing.yaml" <<'RULES'
rules:
  dependencies:
    forbidden:
      - name: web-not-to-db
        severity: error
        fix: "Call the service instead of the database."
        from: { path: "^src/main/java/shop/web/" }
        to: { path: "^src/main/java/shop/db/" }
RULES
cat > "$project/src/main/java/shop/db/Store.java" <<'JAVA'
package shop.db;
public class Store {}
JAVA
cat > "$project/src/main/java/shop/web/Page.java" <<'JAVA'
package shop.web;
public class Page { Object store = new shop.db.Store(); }
JAVA
cat > "$project/src/test/java/shop/ArchitectureTest.java" <<'JAVA'
package shop;
import io.github.benbahrenburg.rulebearing.junit5.RulebearingRules;
import java.util.stream.Stream;
import org.junit.jupiter.api.DynamicTest;
import org.junit.jupiter.api.TestFactory;
class ArchitectureTest {
  @TestFactory
  @RulebearingRules
  Stream<DynamicTest> rules(Stream<DynamicTest> rules) { return rules; }
}
JAVA

# run <log> <maven arguments>: Maven over the project with its own local repository and home.
run() {
  local log="$1"
  shift
  "$here/mvnw" -B -ntp -f "$(native "$project/pom.xml")" "-Dmaven.repo.local=$(native "$work/m2")" \
    "-Duser.home=$home" "-DargLine=-Duser.home=$home" "$@" >"$log" 2>&1
}
# refused <what> <maven arguments>: the build fails and names the fix.
refused() {
  local what="$1"
  shift
  if run "$work/log" "$@"; then
    cat "$work/log" >&2
    echo "smoke.sh: $what let a broken rule pass" >&2
    exit 1
  fi
  if ! grep -q "Call the service instead of the database." "$work/log"; then
    cat "$work/log" >&2
    echo "smoke.sh: $what did not print the rule's fix" >&2
    exit 1
  fi
}
refused "rulebearing-junit5" test
refused "rulebearing-maven-plugin" verify -DskipTests -Drulebearing.arguments=--output-type,err-long
cat > "$project/src/main/java/shop/web/Page.java" <<'JAVA'
package shop.web;
public class Page {}
JAVA
if ! run "$work/log" clean verify; then
  cat "$work/log" >&2
  echo "smoke.sh: a project that keeps its rules did not build" >&2
  exit 1
fi
echo "maven smoke: rulebearing $version from $repository: the launcher, rulebearing:check and rulebearing-junit5 ran; a broken rule failed the build"
