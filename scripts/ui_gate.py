"""Bind native and browser acceptance to the tree used to sign EvonWork."""

import ast
import hashlib
import json
import os
import re
import subprocess
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

import work_audit
from ui_audit import PAGES

ROOT = Path(__file__).resolve().parents[1]
STAMP = ROOT / ".build/ui-passed.json"
FULL_REPORT = ROOT / ".build/client-tests.xml"
TESTS = (
    "test_console_layout",
    "test_setup_browser",
    "test_ui_audit",
    "test_ui_gate",
    "test_work_ui",
    "test_work_memory",
)


def inventory():
    """Check that the route registry and the audited destinations agree."""
    app = (ROOT / "src/evoninfer/static/app.js").read_text()
    routes = app.split("const pages = {", 1)[1].split("};", 1)[0]
    names = re.findall(r"^  (\w+)(?=[:,])", routes, re.M)
    if sorted(names) != sorted(PAGES):
        raise ValueError("Every registered route needs a rendered check")
    work_inventory()
    return list(PAGES)


def work_inventory():
    """Require a capture for each Work state even on lint-only hosts."""
    tree = ast.parse((ROOT / "scripts/work_audit.py").read_text())
    views = []
    for node in ast.walk(tree):
        if (
            isinstance(node, ast.Call)
            and isinstance(node.func, ast.Attribute)
            and isinstance(node.func.value, ast.Name)
            and node.func.value.id == "self"
            and node.func.attr in {"matrix", "dialog"}
            and node.args
            and isinstance(node.args[0], ast.Constant)
        ):
            views.append(node.args[0].value)
    if sorted(views) != sorted(work_audit.VIEWS):
        raise ValueError(
            "Every registered Work state needs exactly one capture"
        )
    return views


def provenance():
    """Bind a clean client checkout to its audited page inventory."""
    subprocess.run(
        [
            "git",
            "diff",
            "--quiet",
            "HEAD",
            "--",
            "src",
            "native",
            "desktop",
            "scripts",
            "tests",
            "Makefile",
            "pyproject.toml",
            "uv.lock",
        ],
        cwd=ROOT,
        check=True,
    )
    return dict(
        source=subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True
        ).strip(),
        pages=inventory(),
        work=sorted(work_audit.inventory()),
    )


def verify_tests(path):
    """Reject failed, incomplete or skipped browser runs."""
    cases = list(ET.parse(path).iter("testcase"))
    if any(
        list(case.iterfind("skipped"))
        or case.find("failure") is not None
        or case.find("error") is not None
        for case in cases
    ):
        raise ValueError("Failed or skipped test case")
    names = {case.attrib["name"] for case in cases}
    required = {
        f"{test}[{engine}]"
        for engine in ("webkit", "chromium")
        for test in (
            "test_navigation_matrix",
            "test_work_matrix",
            "test_memory_work_client",
        )
    }
    for module in TESTS:
        tests = (ROOT / f"tests/{module}.py").read_text()
        for name in re.findall(r"^def (test_\w+)\(", tests, re.M):
            if not any(actual.split("[")[0] == name for actual in names):
                raise ValueError(f"UI test missing from run: {name}")
    if not required <= names:
        raise ValueError("Both browser matrices are required")
    return len(cases)


class Collection:
    """Account for all parametrized cases, including any deselected by pytest."""

    def __init__(self):
        self.count = 0
        self.excluded = 0

    def pytest_deselected(self, items):
        """Count exclusions even if the filtered run succeeds."""
        self.excluded += len(items)

    def pytest_collection_finish(self, session):
        """Record the expected number of completed tests."""
        self.count = len(session.items)


def full_receipt():
    """Bind a passing full Mac test report to the current client revision."""
    count = verify_tests(FULL_REPORT)
    modules = {
        case.attrib["classname"]
        for case in ET.parse(FULL_REPORT).iter("testcase")
    }
    for path in (ROOT / "tests").rglob("test_*.py"):
        name = ".".join(path.relative_to(ROOT).with_suffix("").parts)
        if not any(m == name or m.startswith(name + ".") for m in modules):
            raise ValueError(f"Missing test module: {name}")
    return dict(
        **provenance(),
        tests=count,
        report_sha256=hashlib.sha256(FULL_REPORT.read_bytes()).hexdigest(),
    )


def native_checks():
    """Run the UI prerequisites serially and retain independent failures."""
    return subprocess.run(
        [
            "make",
            "-k",
            "-j1",
            "ui-format-lint",
            "ui-coverage-lint",
            "desktop-toolbar-test",
        ],
        cwd=ROOT,
        check=False,
    ).returncode


def run_full():
    """Exercise the entire suite once on the same revision as native checks."""
    import pytest

    STAMP.unlink(missing_ok=True)
    FULL_REPORT.unlink(missing_ok=True)
    before = provenance()
    native_status = native_checks()
    collection = Collection()
    os.environ.pop("PYTEST_ADDOPTS", None)
    result = pytest.main(
        ["-q", "tests", "-o", "xfail_strict=true", f"--junitxml={FULL_REPORT}"],
        plugins=[collection],
    )
    if native_status or result or collection.excluded:
        raise SystemExit(
            f"UI prerequisites exit {native_status}, pytest exit {result}, "
            f"deselected {collection.excluded}"
        )
    receipt = full_receipt()
    if receipt["tests"] != collection.count or before != provenance():
        raise ValueError("Incomplete test run or changed client revision")
    STAMP.write_text(json.dumps(receipt))
    print(f"Full Mac suite passed with {collection.count} tests")


def require_pass():
    """Reject stale, filtered or UI-only runs before distribution signing."""
    if not (
        STAMP.exists()
        and FULL_REPORT.exists()
        and json.loads(STAMP.read_text()) == full_receipt()
    ):
        raise ValueError(
            "Run make client-acceptance on the clean signing revision"
        )


if __name__ == "__main__":
    if sys.argv[1:] == ["inventory"]:
        print("Server pages:", ", ".join(inventory()))
        print("Work views:", ", ".join(work_audit.VIEWS))
    elif sys.argv[1:] == ["full"] and sys.platform == "darwin":
        run_full()
    elif sys.argv[1:] == ["stamp"] and sys.platform == "darwin":
        count = verify_tests(ROOT / ".build/ui-tests.xml")
        STAMP.write_text(json.dumps(provenance()))
        print(f"Mac UI acceptance passed with {count} browser checks")
    else:
        raise SystemExit("Expected inventory, full or stamp")
