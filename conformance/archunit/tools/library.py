# Copyright (c) 2026 Ben Bahrenburg. MIT licence: see LICENSE.
"""What ArchUnit's library API was asked, as this repository's rule families.

Layered and onion architectures, slices, modules, PlantUML diagrams and the general coding rules.
`port.py` uses it for every record the element vocabulary does not cover.

Plan: docs/plans/pending/0006-java-archunit.md, Step 7.
Decision: docs/adr/0087-layers-by-name-and-a-graph-narrowed-by-type.md.
"""

from __future__ import annotations

import re
from typing import TYPE_CHECKING, Any

from vocabulary import API, CONDITION, PREDICATE, Expression, UnportedError

if TYPE_CHECKING:
    from vocabulary import Vocabulary

Record = dict[str, Any]
# A rule family, the entry under it and what the entry is expected to find.
Case = tuple[str, Expression, Expression]

# `SlicesShouldTest.slice_rules_should_ignore_configured_dependencies` adds one of these after
# another to its rule; the description says none of them.
IGNORED_IN_TURN: tuple[Expression, ...] = (
    {"from": r"\.first\.three\."},
    {"from": r"\.FirstAnyPkgClass$", "to": r"\.SomePkgSubclass$"},
    {"from": r"\.SecondAnyClass$", "to": r"\.FirstAnyPkgClass$"},
    {"to": r"\.some\.pkg\."},
)
# `GivenSlicesTest` matches the description, "Slice <name>"; `where` reads the name.
WHERE = {
    "have description matching '.*first.*'": "first",
    "have description matching '.*first.*' or have description matching '.*second.*'": (
        "first|second"
    ),
    "have description matching '.*' and have description matching 'nothing' "
    "or have description matching '.*(first|some).*'": "^nothing$|first|some",
}
RINGS = {
    "domain models": "domainModels",
    "domain services": "domainServices",
    "application services": "applicationServices",
}
# `GeneralCodingRules`, and the rule of `rulebearing:java-coding-rules` that says the same.
CODING = {
    "access standard streams": "no-standard-streams",
    "access @Deprecated members or should depend on @Deprecated classes": "no-deprecated-api",
    "call constructor AssertionError.<init>()": "assertions-should-have-detail-message",
}


def preset_rule(should: str) -> str | None:
    """The rule of `rulebearing:java-coding-rules` that says the same."""
    if should.startswith("depend on classes that have fully qualified name 'java.sql.Date'"):
        return "old-date-and-time-classes-should-not-be-used"
    return CODING.get(should)


def quoted(text: str) -> list[str]:
    """What stands between single quotes."""
    return re.findall(r"'([^']*)'", text)


def exactly(name: str) -> str:
    """The pattern of one full name."""
    return "^" + re.sub(r"([.$])", r"\\\1", name) + "$"


def unread(text: str) -> SystemExit:
    """A description this tool should know and does not."""
    return SystemExit(f"not read: {text[:300]}")


def end(text: str) -> str | None:
    """One end of an ignored dependency, or nothing for any class."""
    if text == "always true":
        return None
    if m := re.fullmatch(r"(?:equivalent to|name) '?([\w.$]+)'?", text):
        return exactly(m[1])
    if m := re.fullmatch(r"simple name (starting with|containing) '(\w+)'", text):
        before = "" if m[1] == "starting with" else "[^.$]*"
        return rf"[.$]{before}{m[2]}[^.$]*$"
    raise UnportedError(PREDICATE, text)


def ignored(text: str | None) -> list[Expression]:
    """`dependency A -> B or dependency C -> D`, as `ignoreDependency`."""
    out = []
    for one in re.split(r" or (?=dependency )", text or ""):
        if one and one != "always false":
            ends = [end(side) for side in one.removeprefix("dependency ").split(" -> ")]
            out.append({k: v for k, v in zip(("from", "to"), ends, strict=True) if v})
    return out


def constrain(entry: Expression, r: Record) -> None:
    """What an architecture ignores, and whether every class must be in it."""
    if left_out := ignored(r["ignored"]):
        entry["ignoreDependency"] = left_out
    contained = r["contained"]
    if contained is None:
        return
    entry["complete"] = True
    if contained != "always false":
        packages = contained.removeprefix("reside in any package [").removesuffix("]")
        if not re.fullmatch(r"'[^']*'(, '[^']*')*", packages):
            raise UnportedError(PREDICATE, contained)
        entry["completeIgnoring"] = quoted(packages)


def architecture_expects(r: Record, empty: list[str]) -> Expression:
    """The dependencies, the classes in no layer and the empty layers ArchUnit reports."""
    rest = [f for f in r["found"] if not f.startswith("layer '")]
    return {
        "dependencies": sorted(f.split(" > ") for f in rest if " > " in f),
        "outside": sorted(f for f in rest if " > " not in f),
        "empty": sorted(empty),
    }


def layers(r: Record) -> Case:
    """`layeredArchitecture()`."""
    head, *lines = r["description"].split("\n")
    m = re.fullmatch(
        r"Layered architecture considering (all dependencies|only dependencies in layers"
        r"|only dependencies in any package \[.*\]), consisting of( \(optional\))?",
        head,
    )
    if not m:
        raise unread(head)
    named = {"all dependencies": "all", "only dependencies in layers": "layers"}
    entries: dict[str, Expression] = {}
    for line in lines:
        if d := re.fullmatch(r"(optional )?layer '([^']*)' \((.*)\)", line):
            entries[d[2]] = {"name": d[2], "package": quoted(d[3])}
            if d[1] or m[2]:
                entries[d[2]]["optional"] = True
        elif d := re.fullmatch(
            r"where layer '([^']*)' may (not |only )(be accessed|access)(.*)", line
        ):
            only = "Only" if d[2] == "only " else "Not"
            by = "BeAccessedBy" if d[3] == "be accessed" else "Access"
            which = "Layers" if only == "Only" else "AnyLayer"
            entries[d[1]][f"may{only}{by}{which}"] = quoted(d[4]) if only == "Only" else True
        else:
            raise unread(line)
    entry: Expression = {
        "layers": list(entries.values()),
        "considering": named.get(m[1], {"packages": quoted(m[1])}),
    }
    constrain(entry, r)
    empty = {quoted(f)[0] for f in r["found"] if f.startswith("layer '")}
    return "layers", entry, architecture_expects(r, list(empty))


def onion(r: Record, inner: Record) -> Case:
    """`onionArchitecture()`; `inner` is the layered architecture it evaluated."""
    head, *lines = r["description"].split(", because ")[0].split("\n")
    entry: Expression = {}
    if head.endswith("(optional)"):
        entry["optional"] = True
    for line in lines:
        if d := re.fullmatch(rf"({'|'.join(RINGS)}) \((.*)\)", line):
            entry[RINGS[d[1]]] = {"package": quoted(d[2])}
        elif d := re.fullmatch(r"adapter '([^']*)' \((.*)\)", line):
            entry.setdefault("adapters", {})[d[1]] = {"package": quoted(d[2])}
        else:
            raise unread(line)
    constrain(entry, inner)
    # A ring nobody wrote takes no part (ADR-0087, item 6); ArchUnit has it hold nothing.
    unwritten = re.findall(r"layer '([^']*)' \(always false\)", inner["description"])
    empty = {quoted(f)[0] for f in r["found"] if f.startswith("layer '")} - set(unwritten)
    names = {ring.removesuffix("s"): key for ring, key in RINGS.items()}
    found = [names.get(e, f"adapter-{e}") for e in empty]
    return "onion", entry, architecture_expects(r, found)


def knots(lines: list[str], modules: str) -> list[list[str]]:
    """The slices of each knot of cycles.

    ArchUnit lists every elementary cycle, up to a limit; here a cycle is a strongly connected
    component.
    """
    out: list[set[str]] = []
    for line in lines:
        way = re.match(r"Cycle detected: (.*?)\n  1\. ", line, re.DOTALL)
        if not way:
            raise unread(line)
        knot = {s.strip().removeprefix(modules) for s in way[1].split("->")}
        for other in [k for k in out if k & knot]:
            out.remove(other)
            knot |= other
        out.append(knot)
    return sorted(sorted(k) for k in out)


class Library:
    """The translation of slices, modules and diagrams, over the vocabulary's types."""

    def __init__(self, words: Vocabulary) -> None:
        """`words` finds the annotations a description names."""
        self.words = words
        self.ignoring: dict[str, int] = {}

    def _made(self, that: str, test: str) -> Expression:
        """How `slices()` or `modules()` makes the slices."""
        if m := re.fullmatch(r"slices matching '(.*?)'(?: that (.*))?", that):
            if "(" not in m[1]:
                # Refused before anything is read, so there is nothing `allowEmptyShould` allows.
                raise UnportedError(API, m[1])
            if not m[2]:
                return {"matching": m[1]}
            if m[2] in WHERE:
                return {"matching": m[1], "where": WHERE[m[2]]}
        elif m := re.fullmatch(
            r"modules defined by packages '(.*?)'(?: deriving name from pattern '(.*)')?", that
        ):
            return {"matching": m[1], **({"naming": m[2]} if m[2] else {})}
        elif m := re.fullmatch(r"modules defined by annotation @(\w+)", that):
            by = {"annotation": self.words.named(m[1], test)}
            if m[1] == "TestAnnotationCustomName":
                by["name"] = "customName"
            return {"definedBy": by}
        elif re.fullmatch(
            r"modules defined by root classes (?:(?: or )?equivalent to [\w.$]+)+", that
        ):
            names = re.findall(r"equivalent to ([\w.$]+)", that)
            roots = {"kind": "type", "where": {"haveFullName": names}}
            return {"definedBy": {"rootClasses": roots}}
        raise UnportedError(PREDICATE, that)

    @staticmethod
    def _judged(entry: Expression, r: Record) -> Expression:
        """Writes the condition into `entry`; returns what it is expected to find."""
        should, lines = r["should"], r["lines"]
        if should == "be free of cycles":
            entry["should"] = "beFreeOfCycles"
            return {"cyclic": knots(lines, "Slice ")}
        if should == "not depend on each other":
            entry["should"] = "notDependOnEachOther"
            pairs = [re.match(r"Slice (.*?) depends on Slice (.*?):\n", x) for x in lines]
            return {"pairs": sorted({m.groups() for m in pairs if m})}
        if m := re.fullmatch(
            r"respect their allowed dependencies (?:always false|declared in '(\w+)') "
            r"considering only dependencies between modules",
            should,
        ):
            allowed = {"fromAnnotation": m[1]} if m[1] else {}
            entry["should"] = {"respectAllowedDependencies": allowed}
            pairs = [re.match(r"Module Dependency \[(.*?) -> (.*?)\]:\n", x) for x in lines]
            return {"pairs": sorted({m.groups() for m in pairs if m})}
        if m := re.fullmatch(
            r"only depend on each other through packages declared in '(\w+)'", should
        ):
            through = {"annotation": entry["definedBy"]["annotation"], "packages": m[1]}
            entry["should"] = {"onlyDependThrough": through}
            return {"dependencies": sorted(f.split(" > ") for f in r["found"])}
        if should in ("report all as violations", ""):
            # The upstream test reads which slices there are; the condition is its own.
            entry["should"] = "beFreeOfCycles"
            names = [re.sub(r"^ArchModule\{.*name=(.*)\}$", r"\1", o) for o in r["found"]]
            return {
                "slices": sorted({n.removeprefix("Slice ") for n in names or r["pass"] + r["fail"]})
            }
        raise UnportedError(CONDITION, should)

    def slices(self, r: Record) -> Case:
        """`slices()` and `modules()`."""
        entry = self._made(r["that"], r["test"])
        want = self._judged(entry, r)
        if r["method"] == "slice_rules_should_ignore_configured_dependencies":
            count = self.ignoring.get(r["should"], 0)
            self.ignoring[r["should"]] = count + 1
            if count:
                entry["ignoreDependency"] = list(IGNORED_IN_TURN[:count])
        elif r["method"] == "ignoring_dependencies_can_be_applied_before_other_methods":
            origins = ("ClassOne", "ClassOneOne", "ClassTwoOne")
            entry["ignoreDependency"] = [{"from": rf"\.{name}$"} for name in origins]
        return "slices", entry, want if r["pass"] or r["fail"] else {"vacuous": True}


def diagram(r: Record, file: str) -> Case:
    """`adhereToPlantUmlDiagram(...)`, over the diagram written to `file`."""
    m = re.fullmatch(
        r"adhere to PlantUML diagram <[^>]*>"
        r"(?: while ignoring dependencies (not contained in the diagram"
        r"|outside of packages \[.*?\]))?((?:, ignoring dependencies .*)?)",
        r["should"],
    )
    if not m:
        raise unread(r["should"])
    considering: object = "all"
    if m[1]:
        considering = "diagram" if m[1].startswith("not") else {"packages": quoted(m[1])}
    entry = {"select": {"kind": "type"}, "adhereTo": file, "considering": considering}
    left_out = []
    for one in m[2].split(", ignoring dependencies ")[1:]:
        if d := re.fullmatch(r"with (origin|target) equivalent to ([\w.$]+)", one):
            left_out.append({"from" if d[1] == "origin" else "to": exactly(d[2])})
        elif d := re.fullmatch(r"from ([\w.$]+) to ([\w.$]+)", one):
            left_out.append({"from": exactly(d[1]), "to": exactly(d[2])})
        else:
            raise unread(one)
    if left_out:
        entry["ignoreDependencies"] = left_out
    return "diagrams", entry, {"pass": sorted(r["pass"]), "fail": sorted(r["fail"])}
