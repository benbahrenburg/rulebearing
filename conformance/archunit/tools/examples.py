# Copyright (c) 2026 Ben Bahrenburg. MIT licence: see LICENSE.
"""What ArchUnit finds with its own example rules, for `crates/rb-cli/tests/gate3_examples.rs`.

`conformance/archunit/scripts/port.sh` runs ArchUnit's integration test with the recorder: it
evaluates every rule of `archunit-example/example-plain` and fails unless the violations are the
ones the test expects, so what a passing run recorded is what the test expects. This tool writes
`examples/expected.json`: for each example test method, the objects that violate its rules and the
dependencies the violations are about, as `[origin class, target class]`.

Usage: python3 -I conformance/archunit/tools/examples.py <recorded.jsonl>

Plan: docs/plans/pending/0006-java-archunit.md, Step 7.
Decision: docs/adr/0009-conformance-suites-as-specification.md.
"""

from __future__ import annotations

import collections
import json
import re
import sys
from pathlib import Path
from typing import Any

OUT = Path(__file__).resolve().parent.parent / "examples" / "expected.json"
PACKAGE = "com.tngtech.archunit.exampletest."
# `method <a.B.c(int)>`, `class <a.B>`: what a violation names, and its sort.
NAMED = re.compile(r"(\w+) <((?:[^<>]|<init>|<clinit>)+)>")
MEMBERS = {"method", "constructor", "field"}
ARCHITECTURES = {"LayeredArchitectureTest", "OnionArchitectureTest"}
COMMENT = (
    "What ArchUnit 1.5.1 finds with the rules of its example tests, recorded while its integration "
    "test, which fails on any other violation, passed. Written by "
    "conformance/archunit/tools/examples.py."
)


def class_of(sort: str, name: str) -> str:
    """The class a violation names, or the class of the member it names."""
    name = name.split("(", maxsplit=1)[0]
    return name.rsplit(".", 1)[0] if sort.lower() in MEMBERS else name


def dependencies(lines: list[str]) -> set[tuple[str, str]]:
    """The dependencies in the text of the violations."""
    out = set()
    for line in "\n".join(lines).splitlines():
        named = [class_of(*m.groups()) for m in NAMED.finditer(line) if m[1] != "Parameter"]
        if len(named) >= 2:  # noqa: PLR2004 - an origin and a target
            out.add((named[0], named[-1]))
    return out


def main() -> None:
    """Reads the record, writes the expectations."""
    failing: dict[str, set[str]] = collections.defaultdict(set)
    between: dict[str, set[tuple[str, str]]] = collections.defaultdict(set)
    with Path(sys.argv[1]).open(encoding="utf-8") as lines:
        for line in lines:
            r: dict[str, Any] = json.loads(line)
            test, method = r["test"] or "", r["method"]
            if not test.startswith(PACKAGE) or ".junit5." in test:
                continue
            name = test.removeprefix(PACKAGE)
            # An architecture is evaluated whole and layer by layer; the whole says everything.
            if name in ARCHITECTURES and "kind" not in r:
                continue
            key = f"{name}.{method}"
            failing[key] |= set(r.get("fail", []))
            between[key] |= dependencies(r["lines"])
    tests = {
        key: {"objects": sorted(failing[key]), "dependencies": sorted(between[key])}
        for key in sorted(failing)
    }
    document = {"$comment": COMMENT, "pin": "", "tests": tests}
    document["pin"] = (OUT.parent.parent / "PIN").read_text(encoding="utf-8").strip()
    OUT.write_text(json.dumps(document, indent=1) + "\n", encoding="utf-8")
    print(f"{len(tests)} example tests")  # noqa: T201 - a command-line tool's result


if __name__ == "__main__":
    main()
