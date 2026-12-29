# Copyright (c) 2026 Ben Bahrenburg. MIT licence: see LICENSE.
"""Collects the classes gate 3's cases are about, and the JDK types they name.

From a built ArchUnit checkout and the rules `scripts/port.sh` recorded in it:

- `fixtures/classes/`, the classes the recorded rules were checked against and the test classes
  those name, as ArchUnit's own build compiled them, with their sources in `fixtures/src/`;
- `examples/<build>/`, the classes and sources of `archunit-example/example-plain`, one build for
  each of its packages, and `examples/tests/`, its tests as they are written, with their settings
  and frozen violations: what `import archunit` reads;
- `SHA256SUMS` in both folders;
- the JDK's own class files among them, into a folder outside this repository, with a source file
  for each that holds its package only: `graphs/jdk.json` is the graph of that folder.

Usage: python3 -I conformance/archunit/tools/fixtures.py <checkout> <recorded.jsonl> \
         <jdk modules, extracted> <jdk folder to write>

Plan: docs/plans/pending/0006-java-archunit.md, Step 7.
Decision: docs/adr/0009-conformance-suites-as-specification.md.
"""

from __future__ import annotations

import hashlib
import json
import re
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# Rules over random or generated input, and those whose violations are texts.
WITHOUT_CLASSES = re.compile("Random|Performance|freeze")


EXAMPLE = "com/tngtech/archunit/example"
# The builds under `examples/`, with the files and packages of the example each has.
BUILDS = {
    "api": ("AppModule", "ModuleApi"),
    "cycles": ("cycles",),
    "layers": ("layers",),
    "onion": ("onionarchitecture", "onionarchitecture_by_annotations"),
    "shopping": ("shopping",),
}


def path_of(name: str) -> str:
    """The class file of a class."""
    return name.replace(".", "/") + ".class"


def recorded(record: Path) -> set[str]:
    """The classes the recorded rules were checked against."""
    out: set[str] = set()
    with record.open(encoding="utf-8") as lines:
        for line in lines:
            r = json.loads(line)
            if r["test"] and not WITHOUT_CLASSES.search(r["test"]):
                out |= set(r["classes"])
    return out


def with_named(wanted: set[str], build: Path) -> dict[str, Path]:
    """The recorded classes and the test classes they name, with their class files.

    A test class nothing was checked against would bring the whole suite with it.
    """
    test, main = build / "classes/java/test", build / "classes/java/main"
    files = {n: test / path_of(n) for n in wanted if (test / path_of(n)).exists()}
    named: set[str] = set()
    for file in files.values():
        text = file.read_bytes().decode("latin-1")
        named |= {m.replace("/", ".") for m in re.findall(r"com/tngtech/archunit/[\w/$]+", text)}
    for name in sorted(named - wanted):
        if (test / path_of(name)).exists() and not name.rsplit(".", 1)[-1].endswith("Test"):
            files[name] = test / path_of(name)
    for name in wanted - files.keys():
        if (main / path_of(name)).exists():
            files[name] = main / path_of(name)
    return files


def sources(name: str, file: Path, checkout: Path) -> list[tuple[str, Path]]:
    """The source files a class file names, or the one its name says."""
    package, simple = name.rsplit(".", 1)
    names = {m.decode() for m in re.findall(rb"(\w+\.java)", file.read_bytes())}
    names.add(simple.partition("$")[0] + ".java")
    folder = package.replace(".", "/")
    return [
        (f"{folder}/{source}", checkout / "archunit/src" / part / "java" / folder / source)
        for source in sorted(names)
        for part in ("test", "main")
        if (checkout / "archunit/src" / part / "java" / folder / source).exists()
    ]


def copy(copies: dict[str, Path], out: Path, stale: list[str]) -> None:
    """Writes the files into `out` in place of the folders that are stale, with their hashes."""
    for folder in stale:
        if (out / folder).exists():
            shutil.rmtree(out / folder)
    for to, file in copies.items():
        (out / to).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(file, out / to)
    sums = [
        f"{hashlib.sha256((out / to).read_bytes()).hexdigest()}  {to}\n" for to in sorted(copies)
    ]
    (out / "SHA256SUMS").write_text("".join(sums), encoding="utf-8")


def write(files: dict[str, Path], checkout: Path) -> None:
    """Writes the fixtures and their hashes."""
    copies = {f"classes/{path_of(name)}": file for name, file in files.items()}
    for name, file in files.items():
        copies |= {f"src/{to}": source for to, source in sources(name, file, checkout)}
    copy(copies, ROOT / "fixtures", ["classes", "src"])


def write_examples(checkout: Path) -> None:
    """Writes the example's builds and their hashes."""
    plain = checkout / "archunit-example/example-plain"
    copies: dict[str, Path] = {}
    for build, parts in BUILDS.items():
        for kind, root in (("classes", "build/classes/java/main"), ("src", "src/main/java")):
            here = plain / root / EXAMPLE
            for part in parts:
                files = (
                    (here / part).rglob("*") if (here / part).is_dir() else here.glob(f"{part}.*")
                )
                copies |= {
                    f"{build}/{kind}/{f.relative_to(plain / root).as_posix()}": f
                    for f in files
                    if f.is_file()
                }
    diagram = "shopping_example.puml"
    copies[diagram] = plain / "src/test/resources/com/tngtech/archunit/exampletest" / diagram
    for part in ("java/com/tngtech/archunit/exampletest", "resources"):
        for file in (plain / "src/test" / part).rglob("*"):
            if file.is_file() and not set(file.parts) & {"extension", "META-INF", "log4j2.xml"}:
                copies[f"tests/{file.relative_to(plain).as_posix()}"] = file
    copy(copies, ROOT / "examples", [*BUILDS, "tests"])


def write_jdk(names: set[str], modules: Path, out: Path) -> None:
    """The JDK's class files, each with a source file that says its package."""
    for name in names:
        file = next(iter(sorted(modules.glob(f"*/{path_of(name)}"))), None)
        if file is None:
            message = f"no module of the JDK holds {name}"
            raise SystemExit(message)
        copy = out / "classes" / path_of(name)
        copy.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(file, copy)
        package, simple = name.rsplit(".", 1)
        source = out / "src" / package.replace(".", "/") / (simple.partition("$")[0] + ".java")
        source.parent.mkdir(parents=True, exist_ok=True)
        source.write_text(f"package {package};\n", encoding="utf-8")


def main() -> None:
    """Writes the fixtures, the examples and the JDK folder."""
    checkout, record, modules, out = (Path(a) for a in sys.argv[1:5])
    wanted = recorded(record)
    files = with_named(wanted, checkout / "archunit/build")
    write(files, checkout)
    write_examples(checkout)
    write_jdk(wanted - files.keys(), modules, out)
    print(f"{len(files)} classes, {len(wanted - files.keys())} of the JDK")  # noqa: T201 - its result


if __name__ == "__main__":
    main()
