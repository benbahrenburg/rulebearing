# Copyright (c) 2026 Ben Bahrenburg. MIT licence: see LICENSE.
"""Ports ArchUnit's own tests to data-driven cases.

`conformance/archunit/scripts/port.sh` runs ArchUnit's `lang` and `library` tests with a recorder
in `ArchRule`: every rule a test evaluates, in ArchUnit's own description, with the classes it was
checked against and the objects that satisfied and violated it. This tool translates each rule and
writes:

- `ported/<TestClass>.yaml`, the cases (JSON text, which is YAML);
- `diagrams/`, the PlantUML diagrams the cases name;
- `ported.json` and `unported.json`, the counts and every test with a rule no rule here says.

Usage: python3 -I conformance/archunit/tools/port_archunit.py <recorded.jsonl>

Plan: docs/plans/pending/0006-java-archunit.md, Step 7.
Decision: docs/adr/0009-conformance-suites-as-specification.md.
"""

from __future__ import annotations

import collections
import hashlib
import json
import re
import sys
from pathlib import Path
from typing import TYPE_CHECKING, Any

# `python3 -I` leaves the script's own folder off the path.
sys.path.insert(0, str(Path(__file__).resolve().parent))

import library
from vocabulary import API, CONDITION, Expression, UnportedError, Vocabulary, types

if TYPE_CHECKING:
    from collections.abc import Iterator

ROOT = Path(__file__).resolve().parent.parent
PACKAGE = "com.tngtech.archunit."
# Random input and timings are properties of ArchUnit's own code.
NOT_RULES = re.compile("Random|Performance")
PROXY = re.compile(
    r"directly call other methods declared in the same class that "
    r"(?:are annotated with @(\w+)|have name '(\w+)')"
)
ACCESS = re.compile(
    r"\w[\w ]* <([^<>]+)\.<?[\w$]+>?(\(.*?\))?> (?:calls|gets|sets) \w+ "
    r"<([^<>]+)\.(<?[\w$]+>?)(?:\(.*?\))?> in "
)

COMMENT = (
    "Conformance gate 3 (docs/adr/0009-conformance-suites-as-specification.md): `ported` may only "
    "rise. Written by conformance/archunit/tools/port_archunit.py. `total` counts every case and "
    "every unported entry; `ported` counts the cases in ported/*.yaml."
)
UNPORTED = (
    "The rules of ArchUnit's own tests with no case in ported/, each with a reason, written by "
    "conformance/archunit/tools/port_archunit.py (docs/plans/pending/0006-java-archunit.md, "
    "Step 7). `rule` is what no rule here says, in ArchUnit's words. Reasons: custom-predicate and "
    "custom-condition (Java code the test passes to the rule); api-only (ArchUnit's own "
    "configuration, with no counterpart in a rule)."
)


def records(path: Path) -> Iterator[library.Record]:
    """The recorded rules, each different one once, in the order they were evaluated."""
    seen = set()
    with path.open(encoding="utf-8") as lines:
        for line in lines:
            r = json.loads(line)
            r["lines"].sort()
            # An object without a text of its own is named by its address.
            same = re.sub(r"@[0-9a-f]+", "", json.dumps(r, sort_keys=True))
            digest = hashlib.sha256(same.encode()).digest()
            if digest in seen or not r["test"] or NOT_RULES.search(r["test"]):
                continue
            seen.add(digest)
            r.setdefault("kind", "rule")
            yield r


def blamed_on_the_compiler(r: library.Record) -> set[str]:
    """The classes accessed only by what javac adds for Java 8.

    `Foo(Foo$1)`, which calls the private `Foo()`, and `this$0`: neither has a row (ADR-0043,
    item 6), so a class that violates `only be accessed by` through nothing else passes.
    """
    if not re.fullmatch(r"only be accessed by classes that .*", r["should"]):
        return set()
    written: dict[str, set[bool]] = collections.defaultdict(set)
    for line in r["lines"]:
        if not (m := ACCESS.match(line)):
            raise library.unread(line)
        origin, parameters, target, name = m.groups()
        bridge = origin == target and re.search(r"\$\d+\)$", parameters or "")
        written[target].add(name != "this$0" and not bridge)
    return {c for c in r["fail"] if written.get(c) == {False}}


def without_the_compilers(r: library.Record) -> tuple[set[str], set[str]]:
    """The objects that satisfied and violated the rule, without what the compiler adds.

    That has no row (ADR-0043, item 6). A bridge method has the name and the parameters of the
    method it leads to, so one of the two goes, not both.
    """
    made: collections.Counter[str] = collections.Counter(r["made"])
    verdicts: tuple[set[str], set[str]] = (set(), set())
    for verdict, kept in zip(("pass", "fail"), verdicts, strict=True):
        for o in r[verdict]:
            if made[o] > 0:
                made[o] -= 1
            else:
                kept.add(o)
    return verdicts


def element(words: Vocabulary, r: library.Record, name: str) -> Expression:
    """The rule and the expectation of a rule over classes or members."""
    if "non_resolvable" in r["method"]:
        raise UnportedError(API, r["should"])
    # A frozen rule's violations are texts the test gives; the coding rule compares two packages.
    if name == "FreezingArchRuleTest" or r["should"].startswith("reside in the same package as"):
        raise UnportedError(CONDITION, r["should"])
    selected = False
    rule: Expression
    if coding := library.preset_rule(r["should"]):
        rule = {"preset": coding}
    elif m := PROXY.fullmatch(r["should"]):
        body: Expression = (
            {"callOwnMethodsAnnotatedWith": types([words.named(m[1], r["test"])])}
            if m[1]
            else {"callOwnMethods": {"kind": "method", "where": {"haveName": m[2]}}}
        )
        rule = {"select": {"kind": "type"}, "should": {"not": body}}
    else:
        rule, selected = words.rule(r["that"], r["should"], r["test"])
    satisfied, violated = without_the_compilers(r)
    blamed = blamed_on_the_compiler(r)
    passed, failed = sorted(satisfied | blamed), sorted(violated - blamed)
    expect: Expression = {"pass": passed, "fail": failed}
    if selected:
        expect = {"selected": sorted(passed + failed)}
    case: Expression = {"rule": rule, "expect": expect}
    if blamed:
        case["compilerMade"] = sorted(blamed)
    return case


class Port:
    """The cases of every test class, and what has none."""

    def __init__(self, known: set[str]) -> None:
        """`known`: the full names of every type in the graphs."""
        self.words = Vocabulary(known)
        self.library = library.Library(self.words)
        self.inner: library.Record = {}
        self.diagrams: dict[str, str] = {}
        self.cases: dict[str, list[Expression]] = collections.defaultdict(list)
        self.unported: dict[tuple[str, str, str, str], None] = {}
        self.seen: set[str] = set()

    def _diagram(self, r: library.Record) -> library.Case:
        text = r["diagram"].rstrip("\n") + "\n"
        file = f"{r['method']}_{hashlib.sha256(text.encode()).hexdigest()[:8]}.puml"
        self.diagrams[file] = text
        return library.diagram(r, file)

    def _translate(self, r: library.Record, name: str) -> Expression | None:
        """The case a record becomes, or nothing for what another record already says."""
        architecture = name in ("LayeredArchitectureTest", "OnionArchitectureTest")
        case: library.Case
        if r["kind"] == "layers":
            self.inner = r
            if name == "OnionArchitectureTest":
                return None
            case = library.layers(r)
        elif r["kind"] == "onion":
            if re.search(r"\bchanged\b", r["description"]):
                return None  # the rule before it, evaluated again under another description
            case = library.onion(r, self.inner)
        elif architecture:
            return None  # one of the rules an architecture is made of
        elif r["that"].startswith(("slices ", "modules ")):
            case = self.library.slices(r)
        elif r["should"].startswith("adhere to PlantUML"):
            case = self._diagram(r)
        else:
            return element(self.words, r, name)
        return dict(zip(("family", "rule", "expect"), case, strict=True))

    def add(self, r: library.Record) -> None:
        """One record."""
        name = r["test"].rsplit(".", 1)[-1].split("$")[0]
        try:
            case = self._translate(r, name)
        except UnportedError as e:
            source = r["test"].split("$")[0]
            self.unported[(source, r["method"], e.reason, e.what)] = None
            return
        if case is None:
            return
        said = r["description"].replace("\n", " ")
        if r["kind"] == "rule":
            said = f"{r['that']} should {r['should']}"
        said = re.sub(r" <plantuml_diagram_[^>]*>", "", said)
        case = {"archunit": said, "architecture": r["classes"], **case}
        signature = json.dumps([name, case], sort_keys=True)
        if signature not in self.seen:
            self.seen.add(signature)
            self.cases[name].append({"id": f"{r['method']}_{len(self.cases[name])}", **case})

    def write(self) -> str:
        """Writes every file; returns the counts."""
        for folder, texts in (
            ("ported", {f"{n}.yaml": pretty({"cases": c}) for n, c in self.cases.items()}),
            ("diagrams", self.diagrams),
        ):
            (ROOT / folder).mkdir(exist_ok=True)
            for old in (ROOT / folder).iterdir():
                if old.name not in texts:
                    old.unlink()
            for file, text in texts.items():
                (ROOT / folder / file).write_text(text, encoding="utf-8")
        entries = [
            {
                "source": f"archunit/src/test/java/{test.replace('.', '/')}.java",
                "test": method,
                "rule": what,
                "reason": reason,
            }
            for test, method, reason, what in sorted(self.unported)
        ]
        pin = (ROOT / "PIN").read_text(encoding="utf-8").strip()
        ported = sum(map(len, self.cases.values()))
        counts: dict[str, Any] = {"$comment": COMMENT, "pin": pin}
        counts |= {"total": ported + len(entries), "ported": ported}
        (ROOT / "ported.json").write_text(pretty(counts, 2), encoding="utf-8")
        unported = {"$comment": UNPORTED, "pin": pin, "entries": entries}
        (ROOT / "unported.json").write_text(pretty(unported, 2), encoding="utf-8")
        return f"{ported} ported, {len(entries)} unported"


def pretty(value: object, indent: int = 1) -> str:
    """JSON text with a newline at its end."""
    return json.dumps(value, indent=indent, ensure_ascii=False) + "\n"


def main() -> None:
    """Reads the record and the graphs, writes the cases."""
    known = set()
    for graph in ("archunit", "jdk"):
        text = (ROOT / "graphs" / f"{graph}.json").read_text(encoding="utf-8")
        known |= {t["fullName"] for t in json.loads(text)["code"]["types"]}
    port = Port(known)
    for r in records(Path(sys.argv[1])):
        port.add(r)
    print(port.write())  # noqa: T201 - a command-line tool's result


if __name__ == "__main__":
    main()
