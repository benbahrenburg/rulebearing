# Copyright (c) 2026 Ben Bahrenburg. MIT licence: see LICENSE.
"""The oracle harness's join (compare.py) and table (table.py) on small, hand-written inputs.

Plan: docs/plans/implemented/0002-wave-2-dotnet-python-element-rules.md, Step 11 (the oracle
harness). Requirement: docs/prd.md#nfr-conf-03. Run with ``pytest testbeds/oracles``.
"""

from __future__ import annotations

import argparse
import json
from typing import TYPE_CHECKING, Any

import compare
import table

if TYPE_CHECKING:
    from pathlib import Path


def junit(tmp_path: Path, cases: str) -> compare.JUnit:
    """A JUnit report holding ``cases``, parsed."""
    path = tmp_path / "rulebearing.xml"
    path.write_text(
        f'<?xml version="1.0"?>\n<testsuites><testsuite name="rulebearing">{cases}'
        "</testsuite></testsuites>\n",
        encoding="utf-8",
    )
    return compare.JUnit(path)


def contract(name: str, verdict: str) -> dict[str, Any]:
    """An import-linter contract as lint_imports_json.py writes it."""
    return {"id": name.lower(), "name": name, "type": "protected", "importLinter": verdict}


IMPORTED: dict[str, Any] = {
    "rules": {
        "dependencies": {
            "forbidden": [
                {"name": "q-rule", "comment": "import-linter contract: Q"},
            ],
            "allowed": [
                {
                    "name": "p-allowed",
                    "comment": "import-linter contract: P",
                    "from": {"path": "^pkg/"},
                    "to": {"path": "^pkg/b\\.py$"},
                },
            ],
        },
    },
}


def test_a_violation_line_drops_the_position_and_the_known_marker(tmp_path: Path) -> None:
    report = junit(
        tmp_path,
        '<testcase name="not-in-allowed"><failure type="error" message="m">'
        "RB-1a2b3c4d pkg/a.py -&gt; pkg/b.py (line 3, column 1)\n"
        "pkg/c.py -&gt; pkg/b.py [known]\n"
        "pkg/d.py -&gt; pkg/b.py (line 9, column 5) [known]\n"
        "pkg/e.py -&gt; pkg/b.py"
        "</failure></testcase>",
    )
    assert report.violations == [
        ("not-in-allowed", "pkg/a.py", "pkg/b.py"),
        ("not-in-allowed", "pkg/c.py", "pkg/b.py"),
        ("not-in-allowed", "pkg/d.py", "pkg/b.py"),
        ("not-in-allowed", "pkg/e.py", "pkg/b.py"),
    ]


def test_a_protected_contract_is_credited_with_its_violation(tmp_path: Path) -> None:
    report = junit(
        tmp_path,
        '<testcase name="not-in-allowed"><failure type="error" message="m">'
        "RB-1 pkg/a.py -&gt; pkg/b.py (line 3, column 1)</failure></testcase>",
    )
    context = {"attribution": compare.Attribution(IMPORTED), "junit": report}
    rows = compare.python_rows(
        {"contracts": [contract("P", "broken")]},
        "",
        context,
    )
    assert rows[0]["violations"] == 1
    assert rows[0]["rulebearing"] == "broken"
    assert rows[0]["verdict"] == "agree"
    assert len(rows) == 1, "no stray row of violations no contract names"


def test_a_repeated_rule_name_still_belongs_to_its_contract() -> None:
    attribution = compare.Attribution(IMPORTED)
    assert attribution.rule("q-rule#2") == "q-rule"
    assert attribution.rule("not-in-allowed#2") == "not-in-allowed"
    assert attribution.rule("other#2") == "other#2"
    assert attribution.rule("q-rule") == "q-rule"


def test_a_rulebearing_error_is_the_verdict_error_not_kept(tmp_path: Path) -> None:
    report = junit(
        tmp_path,
        '<testcase name="q-rule"><error type="vacuous" message="m">m</error></testcase>',
    )
    context = {"attribution": compare.Attribution(IMPORTED), "junit": report}
    rows = compare.python_rows({"contracts": [contract("Q", "kept")]}, "", context)
    assert rows[0]["rulebearing"] == "error"
    assert rows[0]["verdict"] == "error"
    assert rows[0]["reason"] == "rulebearing could not check q-rule (vacuous)"
    assert rows[0]["vacuousRules"] == ["q-rule"]
    summary = compare.summarise(rows)
    assert compare.outcome(summary) == ("compared", False, compare.DISAGREES)


def test_junit_verdicts_let_an_error_win_over_a_failure(tmp_path: Path) -> None:
    junit(
        tmp_path,
        '<testcase name="both"><failure type="error" message="f">a -&gt; b</failure>'
        '<error type="expired" message="e">e</error></testcase>'
        '<testcase name="fails"><failure type="error" message="f">a -&gt; b</failure></testcase>'
        '<testcase name="passes"/>',
    )
    verdicts = compare.junit_verdicts(tmp_path / "rulebearing.xml")
    assert verdicts == {"both": "error", "fails": "fail", "passes": "pass"}
    test = {"test": "Ns.Arch.Layers", "outcome": "Failed"}
    rules = [{"name": "both", "active": True, "reason": "", "row": None, "file": None}]
    row = compare.test_row("dotnet", test, rules, verdicts)
    assert row["verdict"] == "error"
    assert row["rulebearing"] == "error"
    assert "both" in row["reason"]
    rules[0]["name"] = "fails"
    assert compare.test_row("dotnet", test, rules, verdicts)["verdict"] == "agree"


def test_the_outcome_needs_something_compared() -> None:
    def summary(**counts: int) -> dict[str, int]:
        base = {"total": 0, "agree": 0, "disagree": 0, "stays": 0, "not-imported": 0, "error": 0}
        return {**base, **counts}

    assert compare.outcome(summary(total=4, stays=1, **{"not-imported": 3})) == (
        "nothing-compared",
        False,
        compare.NOTHING_COMPARED,
    )
    assert compare.outcome(summary()) == ("nothing-compared", False, compare.NOTHING_COMPARED)
    assert compare.outcome(summary(total=2, agree=1, stays=1)) == ("compared", True, 0)
    assert compare.outcome(summary(total=2, agree=1, disagree=1)) == (
        "compared",
        False,
        compare.DISAGREES,
    )


def test_a_dotnet_row_where_every_test_is_not_imported_compares_nothing(tmp_path: Path) -> None:
    root = tmp_path.resolve()
    tests = root / "tests"
    tests.mkdir()
    (tests / "Arch.cs").write_text("using ArchUnitNET.Fluent;\nclass ArchTests {}\n")
    trx = root / "incumbent.trx"
    trx.write_text(
        f'<TestRun xmlns="{compare.TRX[1:-1]}"><TestDefinitions><UnitTest id="1">'
        '<TestMethod className="Ns.ArchTests" name="Layers" /></UnitTest></TestDefinitions>'
        '<Results><UnitTestResult testId="1" testName="Ns.ArchTests.Layers" outcome="Passed" />'
        "</Results></TestRun>\n",
    )
    imported = root / "imported.yaml"
    imported.write_text("# not imported: a custom predicate\n#  - name: layers\n")
    out = root / "result.json"
    args = argparse.Namespace(
        trx=str(trx),
        imported=str(imported),
        junit=str(root / "absent.xml"),
        tests_dir=str(tests),
        tests_shown="tests",
        cwd=str(root),
        repo="owner/name",
        sha="0" * 40,
        tool="archunitnet",
        out=str(out),
    )
    assert compare.dotnet_main(args) == compare.NOTHING_COMPARED
    document = json.loads(out.read_text())
    assert document["status"] == "nothing-compared"
    assert document["agrees"] is False
    assert document["summary"]["not-imported"] == 1
    assert table.outcome(document, document["results"]) == (
        "nothing compared: every row stays or is not imported"
    )


def test_a_dotnet_test_that_runs_no_rule_stays(tmp_path: Path) -> None:
    root = tmp_path.resolve()
    tests = root / "tests"
    tests.mkdir()
    (tests / "Arch.cs").write_text("using NetArchTest.Rules;\nclass ArchTests {}\n")
    trx = root / "incumbent.trx"
    trx.write_text(
        f'<TestRun xmlns="{compare.TRX[1:-1]}"><TestDefinitions>'
        '<UnitTest id="1"><TestMethod className="Ns.ArchTests" name="Counted" /></UnitTest>'
        '<UnitTest id="2"><TestMethod className="Ns.ArchTests" name="Hidden" /></UnitTest>'
        "</TestDefinitions><Results>"
        '<UnitTestResult testId="1" testName="Ns.ArchTests.Counted" outcome="Passed" />'
        '<UnitTestResult testId="2" testName="Ns.ArchTests.Hidden" outcome="Passed" />'
        "</Results></TestRun>\n",
    )
    imported = root / "imported.yaml"
    imported.write_text(
        "rules:\n  elements:\n"
        "    # Counted()   [Arch.cs:3]\n"
        "    # stays in NetArchTest: the test checks the architecture in C#, not with a rule\n"
        "    # - name: counted\n"
        '    #   comment: "imported from tests/Arch.cs:3"\n'
    )
    out = root / "result.json"
    args = argparse.Namespace(
        trx=str(trx),
        imported=str(imported),
        junit=str(root / "absent.xml"),
        tests_dir=str(tests),
        tests_shown="tests",
        cwd=str(root),
        repo="owner/name",
        sha="0" * 40,
        tool="netarchtest",
        out=str(out),
    )
    assert compare.dotnet_main(args) == compare.NOTHING_COMPARED
    rows = {r["test"]: r for r in json.loads(out.read_text())["results"]}
    assert rows["Ns.ArchTests.Counted"]["verdict"] == "stays"
    counted = rows["Ns.ArchTests.Counted"]
    assert counted["reason"].startswith("stays in NetArchTest: the test checks")
    assert rows["Ns.ArchTests.Hidden"]["verdict"] == "not-imported"
    assert "wrote no entry" in rows["Ns.ArchTests.Hidden"]["reason"]


RULES_TEST = """package com.shop;

import com.tngtech.archunit.junit.ArchTest;

/* class Commented { */
@AnalyzeClasses(packages = "com.shop", importOptions = {A.class, B.class})
class RulesTest {
  @ArchTest
  static final ArchRule layered =
      classes().that().haveName("a; { b") // }
          .should().bePublic();

  @ArchTest(tags = @Tag("x(y)"))
  void checked(JavaClasses classes) {
    ArchRule inner = noClasses().should().bePublic();
    inner.check(classes);
  }

  @ArchTest static final ArchTests taken = ArchTests.in(OtherTest.class);

  @Nested
  class Domain {
    @Test
    void alone() { classes().should(own()).check(all); }
  }
}
"""


def test_a_java_member_is_found_by_the_line_a_rule_starts_at() -> None:
    assert compare.java_members(RULES_TEST) == [
        (8, "RulesTest", "layered"),
        (13, "RulesTest", "checked"),
        (19, "RulesTest", "taken"),
        (23, "Domain", "alone"),
    ]


def java_oracle(root: Path, cases: str, imported: str, report: str) -> argparse.Namespace:
    """An ArchUnit oracle: the build's report, the imported rules and Rulebearing's report."""
    tests = root / "src/test/java"
    tests.mkdir(parents=True)
    (tests / "RulesTest.java").write_text(RULES_TEST)
    (tests / "UnitTest.java").write_text("class UnitTest { void adds() {} }\n")
    reports = root / "reports"
    reports.mkdir()
    (reports / "TEST-one.xml").write_text(f"<testsuite>{cases}</testsuite>")
    (root / "imported.yaml").write_text(imported)
    (root / "rulebearing.xml").write_text(
        f"<testsuites><testsuite>{report}</testsuite></testsuites>"
    )
    return argparse.Namespace(
        reports=str(reports),
        imported=str(root / "imported.yaml"),
        junit=str(root / "rulebearing.xml"),
        tests_dir=str(tests),
        tests_shown="src/test/java",
        cwd=str(root),
        repo="owner/name",
        sha="0" * 40,
        tool="archunit",
        out=str(root / "result.json"),
    )


def java_rule(name: str, line: int, note: str = "") -> str:
    """One rule as the importer writes it, commented out when there is a ``note``."""
    mark = "# " if note else ""
    said = f"    # {note}\n" if note else ""
    return (
        f"{said}    {mark}- name: {name}\n"
        f'    {mark}  comment: "imported from src/test/java/RulesTest.java:{line}"\n'
    )


def test_a_java_test_is_joined_with_the_rules_of_its_member(tmp_path: Path) -> None:
    imported = (
        "rules:\n  elements:\n"
        + java_rule("checked", 15)
        + java_rule("alone", 24, "stays in ArchUnit: the test's own Java, `own()`")
        + "  layers:\n"
        + java_rule("named-otherwise", 9)
        + "      layers:\n        - name: Web\n"
    )
    cases = (
        '<testcase classname="com.shop.RulesTest" name="layered"><failure>x</failure></testcase>'
        '<testcase classname="com.shop.RulesTest" name="checked()" />'
        '<testcase classname="com.shop.AllTest" name="RulesTest &gt; checked" />'
        '<testcase classname="com.shop.RulesTest$Domain" name="alone" />'
        '<testcase classname="com.shop.UnitTest" name="adds" />'
    )
    report = (
        '<testcase name="checked" /><testcase name="named-otherwise:Web-accessed-by-App">'
        '<failure>x</failure></testcase><testcase name="named-otherwise:Web-is-not-empty" />'
    )
    args = java_oracle(tmp_path.resolve(), cases, imported, report)
    assert compare.java_main(args) == 0
    document = json.loads((tmp_path / "result.json").read_text())
    assert {r["test"]: (r["rules"], r["verdict"]) for r in document["results"]} == {
        "com.shop.AllTest.RulesTest > checked": (["checked"], "agree"),
        "com.shop.RulesTest$Domain.alone": (["alone"], "stays"),
        "com.shop.RulesTest.checked()": (["checked"], "agree"),
        "com.shop.RulesTest.layered": (["named-otherwise"], "agree"),
    }
    assert document["outOfScope"] == 1
    assert document["rules"] == {"imported": 2, "commentedOut": 1, "withoutTest": []}


def test_a_new_violation_in_a_class_with_a_frozen_one_is_not_a_disagreement(
    tmp_path: Path,
) -> None:
    def verdict(root: Path, reported: str) -> tuple[int, str]:
        root.mkdir()
        cases = (
            '<testcase classname="com.shop.RulesTest" name="checked"><failure>violated (1 times):\n'
            f"{reported}</failure></testcase>"
        )
        report = (
            '<testcase name="checked"><system-out>ignore: RB-1a2b3c4d src/A.java -&gt; com.shop.A '
            "(line 3, column 1) [known]</system-out></testcase>"
        )
        imported = "rules:\n  elements:\n" + java_rule("checked", 15)
        code = compare.java_main(java_oracle(root.resolve(), cases, imported, report))
        document = json.loads((root / "result.json").read_text())
        return code, document["results"][0]["verdict"]

    in_it = "Method &lt;com.shop.A.run()&gt; calls method &lt;x.Y.z()&gt; in (A.java:9)"
    beside = "Method &lt;com.shop.About.run()&gt; calls method &lt;x.Y.z()&gt; in (About.java:9)"
    assert verdict(tmp_path / "in", in_it) == (compare.NOTHING_COMPARED, "not-imported")
    assert verdict(tmp_path / "beside", beside) == (compare.DISAGREES, "disagree")
    both = f"{in_it}\n{beside}"
    assert verdict(tmp_path / "both", both) == (compare.DISAGREES, "disagree")
    assert verdict(tmp_path / "unread", "a rule of its own") == (compare.DISAGREES, "disagree")


def test_the_table_never_shows_nothing_compared_as_agreement() -> None:
    legacy = {"status": "compared", "detail": ""}
    rows: list[dict[str, Any]] = [{"verdict": "not-imported"}, {"verdict": "stays"}]
    assert table.outcome(legacy, rows).startswith("nothing compared")
    assert table.outcome(legacy, [{"verdict": "agree"}, *rows]) == "agrees"
    assert table.outcome(legacy, [{"verdict": "error"}]) == "1 error"
    assert table.outcome({"status": "error", "detail": "no build"}, []) == "error: no build"


def test_only_oracle_rows_are_table_rows() -> None:
    from pathlib import Path  # noqa: PLC0415 - the one test that builds paths

    for name, expected in [
        ("ardalis__RiverBooks.json", True),
        ("nager__Nager.Date.json", True),
        ("NeVeSpl__NetArchTest.eNhancedEdition.json", True),
        ("ardalis__RiverBooks.plantuml.json", False),
        ("ardalis__RiverBooks.source-mode.json", False),
        ("stop-hook.json", False),
        ("source-mode-precision.json", False),
    ]:
        assert table.is_row(Path(name)) == expected, name
