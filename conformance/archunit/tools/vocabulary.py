# Copyright (c) 2026 Ben Bahrenburg. MIT licence: see LICENSE.
"""ArchUnit's descriptions of predicates and conditions, as element-rule expressions.

`ArchRule.getDescription()` names every predicate and condition of a rule in words ArchUnit chooses,
so what `classes().that()...should()...` builds can be read back from it. `Vocabulary` is the
translation; `port.py` uses it for the rules ArchUnit's own tests evaluate.

Plan: docs/plans/pending/0006-java-archunit.md, Step 7.
Decision: docs/adr/0043-archunit-vocabulary-in-the-graph-and-the-rules.md.
"""

from __future__ import annotations

import re
from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    from collections.abc import Callable

Expression = dict[str, Any]

SUBJECTS: dict[str, tuple[str, Expression | None]] = {
    "classes": ("type", None),
    "members": ("member", None),
    "fields": ("field", None),
    "methods": ("method", {"areNoConstructors": True}),
    "constructors": ("method", {"areConstructors": True}),
    "code units": ("codeUnit", None),
    "static initializers": ("codeUnit", None),
}
SUBJECT = "|".join(SUBJECTS)

# `MembersShouldTest` imports the classes nested in `GivenMembersTest`.
IMPORTED = {"MembersShouldTest": "com.tngtech.archunit.lang.syntax.elements.GivenMembersTest"}

FLAGS = {
    "public": "Public",
    "protected": "Protected",
    "package private": "PackagePrivate",
    "private": "Private",
    "static": "Static",
    "interfaces": "Interfaces",
    "enums": "Enums",
    "annotations": "Annotations",
    "records": "Record",
    "top level classes": "TopLevelClasses",
    "nested classes": "Nested",
    "member classes": "MemberClasses",
    "inner classes": "InnerClasses",
    "local classes": "LocalClasses",
    "anonymous classes": "AnonymousClasses",
}

COMPARISONS = {
    "matching": "Matching",
    "starting with": "StartingWith",
    "ending with": "EndingWith",
    "containing": "Containing",
}

# How a description denies what the rest of it says.
NEGATIONS = (
    (r"^(are|be) not ", r"\1 "),
    (r"^not (be|have|reside|implement|belong|contain|declare)\b", r"\1"),
    (r"^have not (name|full name|simple name)\b", r"have \1"),
    (r"^do not ", ""),
    (r"^don't ", ""),
    (r"^never ", ""),
)

# The conditions over another selection, longest first where one begins as another does.
RELATIONS = {
    "only be accessed by": "onlyBeAccessedBy",
    "only be called by": "onlyBeCalledBy",
    "only have dependent": "onlyHaveDependents",
    "transitively depend on": "transitivelyDependOn",
    "be accessed by": "beAccessedBy",
    "only depend on": "onlyDependOn",
    "only access": "onlyAccess",
    "only call": "onlyCall",
    "depend on": "dependOnAny",
    "access": "accessAny",
}


# The reasons `unported.json` may record: Java code the test passes to the rule, and ArchUnit's own
# configuration.
PREDICATE = "custom-predicate"
CONDITION = "custom-condition"
API = "api-only"


class UnportedError(Exception):
    """A rule no element rule says, with the reason `unported.json` records."""

    def __init__(self, reason: str, what: str) -> None:
        """`reason` is one of the three above; `what` is the text no rule says."""
        super().__init__(f"{reason}: {what}")
        self.reason, self.what = reason, what


def regex(pattern: str) -> str:
    r"""ArchUnit matches the whole text, and writes quoted text as \\Q..\\E."""

    def escaped(quoted: re.Match[str]) -> str:
        return re.sub(r"([.$()\[\]{}^+*?|\\])", r"\\\1", quoted[1])

    return "^(?:" + re.sub(r"\\Q(.*?)\\E", escaped, pattern) + ")$"


def types(names: list[str]) -> Expression:
    """The selector of the types with these full names."""
    return {"kind": "type", "where": {"haveFullName": names if len(names) > 1 else names[0]}}


def split(text: str) -> list[str]:
    """Splits on ` and ` and ` or ` outside quotes and brackets, the words themselves kept."""
    out: list[str] = []
    depth, quote, at, start = 0, False, 0, 0
    while at < len(text):
        c = text[at]
        joint = re.match(r" (and|or) ", text[at:])
        if c == "'":
            quote = not quote
        elif quote:
            pass
        elif c in "[(":
            depth += 1
        elif c in "])":
            depth -= 1
        elif joint and not depth:
            out += [text[start:at], joint[1]]
            at += joint.end()
            start = at
            continue
        at += 1
    return [*out, text[start:]]


class Reading:
    """One predicate being read: what it is about, which side of the rule, whether it is denied."""

    def __init__(self, *, classes: bool, where: bool, test: str) -> None:
        """`classes`: about classes, not members; `where`: in a selection, not a condition."""
        self.classes, self.where, self.test = classes, where, test
        self.denied = False

    def key(self, stem: str, value: object) -> Expression:
        """`{haveX: value}` or its denial, as the side of the rule spells it."""
        low = stem[0].lower() + stem[1:]
        if not self.denied:
            return {low: value}
        if self.where:
            return {("doNotH" + low[1:] if low.startswith("h") else "doNot" + stem): value}
        return {"not" + stem: value}

    def being(self, stem: str, value: object) -> Expression:
        """`{areX: value}` or `{beX: value}`, or its denial."""
        if self.where:
            return {("areNot" if self.denied else "are") + stem: value}
        return {("notBe" if self.denied else "be") + stem: value}


class Vocabulary:
    """The translation, over the types of the fixture graphs."""

    def __init__(self, known: set[str]) -> None:
        """`known`: the full names of every type in the graphs."""
        self.known = known
        maybe = r"(?:equal to |equivalent to )?'?([\w.$]+)'?"
        holds = "members|fields|methods|constructors|code units|static initializers"
        read = [
            (r"be (" + "|".join(FLAGS) + ")", lambda r, m: r.being(FLAGS[m[1]], value=True)),
            (r"be final", lambda r, _: r.key("HaveModifier", ["final"])),
            (r"have modifier (\w+)", lambda r, m: r.key("HaveModifier", [m[1].lower()])),
            (
                (
                    r"be (meta-)?annotated with "
                    r"(?:@([\w.$]+)|(?:equal to|equivalent to) '?([\w.$]+)'?)"
                ),
                self._annotated,
            ),
            (
                rf"be assignable (to|from) {maybe}",
                lambda r, m: r.being("Assignable" + m[1].title(), types([m[2]])),
            ),
            (rf"implement {maybe}", self._implements),
            (
                r"have (?:fully qualified|full) name '(.*)'",
                lambda r, m: r.key("HaveFullName", m[1]),
            ),
            (
                (
                    r"have (full |simple )?name (not )?"
                    r"(matching|starting with|ending with|containing) '(.*)'"
                ),
                self._compared,
            ),
            (r"have simple name '(.*)'", lambda r, m: r.key("HaveName", m[1])),
            (
                r"have name '(.*)'",
                lambda r, m: r.key("HaveFullName" if r.classes else "HaveName", m[1]),
            ),
            (r"reside (in a|in any|outside of) packages? (.*)", self._resides),
            (
                r"belong to any of \[(.*)\]",
                lambda r, m: r.key("BelongToAnyOf", types(m[1].split(", "))),
            ),
            (r"be declared in classes that (.*)", self._declared_in),
            (rf"be declared in {maybe}", lambda r, m: r.being("DeclaredIn", types([m[1]]))),
            (
                r"have raw return type (?:equivalent to )?([\w.$]+)",
                lambda r, m: r.key("HaveReturnType", [m[1]]),
            ),
            (
                r"have raw type (?:equivalent to )?([\w.$]+)",
                lambda r, m: r.key("HaveType", [m[1]]),
            ),
            (
                r"have raw parameter types \[(.*)\]",
                lambda r, m: r.key("HaveParameterTypes", [x for x in m[1].split(", ") if x]),
            ),
            (
                r"have raw parameter types one parameter of type ([\w.$]+)",
                lambda r, m: r.key("HaveParameterTypes", [m[1]]),
            ),
            (
                r"declare throwable of type (?:equivalent to )?([\w.$]+)",
                lambda r, m: r.key("DeclareThrows", types([m[1]])),
            ),
            (r"have only final fields", lambda r, _: r.key("HaveOnlyFinalFields", value=True)),
            (
                r"have only private constructors",
                lambda r, _: r.key("HaveOnlyPrivateConstructors", value=True),
            ),
            (rf"contain any ({holds}) that (.*)", self._contains),
            (r"(not )?(?:equal to|equivalent to) '?([\w.$]+)'?", self._is),
            (r"be there", lambda _r, _m: {"haveNameMatching": ""}),
            (r"be ([\w$]+(?:\.[\w$]+)+)", lambda r, m: r.being("", types([m[1]]))),
        ]
        self.read: list[tuple[str, Callable[[Reading, re.Match[str]], Expression]]] = read

    def named(self, simple: str, test: str) -> str:
        """A type the description gives by its simple name: the test class's own first."""
        outer = test.partition("$")[0]
        imported = IMPORTED.get(outer.rsplit(".", 1)[-1], outer)
        for nested in (f"{outer}${simple}", f"{imported}${simple}"):
            if nested in self.known:
                return nested
        found = {n for n in self.known if re.split(r"[.$]", n)[-1] == simple}
        if not found and simple == "Retention":
            return "java.lang.annotation.Retention"
        if len(found) != 1:
            message = f"{simple} names {sorted(found)[:4]}"
            raise SystemExit(message)
        return found.pop()

    # -- predicates ----------------------------------------------------------------------------

    def _annotated(self, r: Reading, m: re.Match[str]) -> Expression:
        by = types([m[3] or self.named(m[2], r.test)])
        return r.being("MetaAnnotatedWith", by) if m[1] else r.key("HaveAnyAttributes", by)

    @staticmethod
    def _implements(r: Reading, m: re.Match[str]) -> Expression:
        # An interface extends another; ArchUnit does not say it implements it.
        one = r.key("ImplementInterface", types([m[1]]))
        if r.denied:
            return {"any": [one, {"areInterfaces" if r.where else "beInterfaces": True}]}
        return {"all": [one, {"areNotInterfaces" if r.where else "notBeInterfaces": True}]}

    @staticmethod
    def _compared(r: Reading, m: re.Match[str]) -> Expression:
        r.denied = r.denied != bool(m[2])
        full = m[1] == "full " or (r.classes and not m[1])
        stem = ("HaveFullName" if full else "HaveName") + COMPARISONS[m[3]]
        return r.key(stem, regex(m[4]) if m[3] == "matching" else m[4])

    @staticmethod
    def _resides(r: Reading, m: re.Match[str]) -> Expression:
        r.denied = r.denied != (m[1] == "outside of")
        return r.key("ResideInPackage", re.findall(r"'([^']*)'", m[2]))

    def _declared_in(self, r: Reading, m: re.Match[str]) -> Expression:
        where = self.chain(m[1], Reading(classes=True, where=True, test=r.test))
        return r.being("DeclaredIn", {"kind": "type", "where": where})

    def _contains(self, r: Reading, m: re.Match[str]) -> Expression:
        kinds = {
            "members": "member",
            "fields": "field",
            "code units": "codeUnit",
            "static initializers": "codeUnit",
        }
        what = "".join(word.title() for word in m[1].split())
        where = self.chain(m[2], Reading(classes=False, where=True, test=r.test))
        return r.key(f"ContainAny{what}That", {"kind": kinds.get(m[1], "method"), "where": where})

    @staticmethod
    def _is(r: Reading, m: re.Match[str]) -> Expression:
        r.denied = r.denied != bool(m[1])
        return r.being("", types([m[2]]))

    def predicate(self, text: str, r: Reading) -> Expression:
        """One predicate, on the side of the rule `r` says."""
        r = Reading(classes=r.classes, where=r.where, test=r.test)
        said = text
        for denial, rest in NEGATIONS:
            plain = re.sub(denial, rest, said)
            if plain != said:
                said, r.denied = plain, True
                break
        said = re.sub(r"^are ", "be ", said)
        said = re.sub(r"^(declared in|assignable|annotated|meta-annotated)", r"be \1", said)
        for pattern, expression in self.read:
            if m := re.fullmatch(pattern, said):
                return expression(r, m)
        raise UnportedError(PREDICATE if r.where else CONDITION, text)

    def chain(self, text: str, r: Reading) -> Expression:
        """`A and B or C`, folded from the left as `that()` does."""
        first, *rest = split(text)
        out = self.predicate(first, r)
        for joint, predicate in zip(rest[::2], rest[1::2], strict=True):
            out = {"all" if joint == "and" else "any": [out, self.predicate(predicate, r)]}
        return out

    def selector(self, text: str, test: str) -> Expression:
        """`classes that P`, `methods that P`."""
        m = re.fullmatch(rf"({SUBJECT})(?: that (.*))?", text)
        if not m:
            raise UnportedError(PREDICATE, text)
        kind, own = SUBJECTS[m[1]]
        both = [own] if own else []
        if m[2]:
            both.append(self.chain(m[2], Reading(classes=m[1] == "classes", where=True, test=test)))
        if not both:
            return {"kind": kind}
        return {"kind": kind, "where": both[0] if len(both) == 1 else {"all": both}}

    # -- conditions ----------------------------------------------------------------------------

    def _relation(self, stem: str, about: str, subject: str, test: str) -> Expression:
        if stem == "onlyCall" and subject in ("methods", "constructors"):
            # The condition reads the calls of one sort; a call of the other is no violation.
            inner = Reading(classes=False, where=True, test=test)
            where = self.chain(about.split(" that ", 1)[1], inner)
            other = {"areConstructors" if subject == "methods" else "areNoConstructors": True}
            return {"kind": "method", "where": {"any": [other, where]}}
        return self.selector(about, test)

    def _access(self, said: str, test: str) -> tuple[str, Expression] | None:
        """`access field X.y`, `call method where target is X`: the key's stem and its value."""

        def owner(name: str) -> Expression:
            return types([name if "." in name else self.named(name, test)])

        if m := re.fullmatch(
            r"(access|get|set) field (?:where target is ([\w$]+)|([\w$]+)\.(\w+))", said
        ):
            field: Expression = {"type": owner(m[2] or m[3])}
            if m[4]:
                field["name"] = m[4]
            if m[1] != "access":
                field["mode"] = m[1]
            return "accessField", field
        if m := re.fullmatch(r"access target where target (?:is|equivalent to) ([\w$.]+)", said):
            return "accessAny", {"kind": "member", "where": {"areDeclaredIn": owner(m[1])}}
        if m := re.fullmatch(r"call (method|constructor|code unit) where target is ([\w$]+)", said):
            where: Expression = {"areDeclaredIn": owner(m[2])}
            if m[1] == "code unit":
                return "callAny", {"kind": "codeUnit", "where": where}
            where["areConstructors" if m[1] == "constructor" else "areNoConstructors"] = True
            return "callAny", {"kind": "method", "where": where}
        if m := re.fullmatch(r"call (?:method|constructor) ([\w$]+)\.([\w<>]+)\((.*)\)", said):
            parameters = [
                f"java.lang.{p}" if p in ("String", "Object") else p for p in m[3].split(", ") if p
            ]
            name = f"{self.named(m[1], test)}.{m[2]}({', '.join(parameters)})"
            return "callAny", {"kind": "method", "where": {"haveFullName": name}}
        return None

    def condition(self, text: str, r: Reading) -> Expression:
        """One condition."""
        denied = text.startswith("not ")
        said = text[4:] if denied else text

        def key(stem: str) -> str:
            return "not" + stem[0].upper() + stem[1:] if denied else stem

        for words, stem in RELATIONS.items():
            if m := re.fullmatch(rf"{words} (({SUBJECT}) that .*)", said):
                return {key(stem): self._relation(stem, m[1], m[2], r.test)}
        if access := self._access(said, r.test):
            return {key(access[0]): access[1]}
        return {key("exist"): True} if said == "exist" else self.predicate(text, r)

    def _some(self, text: str, r: Reading, *, denied: bool) -> Expression:
        """A condition as the rule states it.

        ArchUnit's "some call is ..." (`ContainAnyCondition`) says nothing of a class without a
        call, so the positive form allows for one.
        """
        out = self.condition(text, r)
        if denied or not r.classes:
            return out
        nothing: Expression = {"haveNameMatching": "^$"}
        if "accessField" in out:
            return {"any": [out, {"onlyAccess": {"kind": "field", "where": nothing}}]}
        if "accessAny" in out and text.startswith("access target"):
            return {"any": [out, {"onlyAccess": {"kind": "member", "where": nothing}}]}
        if "callAny" in out:
            if text.startswith("call method"):
                nothing = {"areConstructors": True}
            elif text.startswith("call constructor"):
                nothing = {"areNoConstructors": True}
            return {"any": [out, {"onlyCall": {"kind": "method", "where": nothing}}]}
        return out

    def should(self, text: str, r: Reading, *, denied: bool) -> Expression:
        """Conditions joined by `and should` and `or should`."""
        first, *rest = re.split(r" (and|or) should ", text)
        out = self._some(first, r, denied=denied)
        for joint, condition in zip(rest[::2], rest[1::2], strict=True):
            both = [out, self._some(condition, r, denied=denied)]
            out = {"all" if joint == "and" else "any": both}
        return out

    def rule(self, that: str, should: str, test: str) -> tuple[Expression, bool]:
        """The element rule, and whether only what it selects is meant."""
        if m := re.fullmatch(r"(the|no) class ([\w.$]+)", that):
            denied, classes = m[1] == "no", True
            select: Expression = {"kind": "type", "where": {"are": [m[2]]}}
        elif m := re.fullmatch(rf"(no )?((?:{SUBJECT})(?: that .*)?)", that):
            denied, classes = bool(m[1]), m[2].startswith("classes")
            select = self.selector(m[2], test)
        else:
            raise UnportedError(PREDICATE, that)
        if should in ("ignored", "condition text"):
            return {"select": select, "should": {"exist": True}}, True
        r = Reading(classes=classes, where=False, test=test)
        condition = self.should(should, r, denied=denied)
        return {"select": select, "should": {"not": condition} if denied else condition}, False
