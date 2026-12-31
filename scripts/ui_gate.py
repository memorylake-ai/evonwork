"""Bind native and browser acceptance to the tree used to sign EvonWork."""

import ast
import hashlib
import json
import os
import plistlib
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


PHASES = ("headless", "desktop")


def desktop_available():
    """Only the interactive phase needs the current user's unlocked session."""
    state = plistlib.loads(
        subprocess.check_output(
            ["/usr/sbin/ioreg", "-n", "Root", "-d1", "-a"], timeout=10
        )
    )
    return any(
        user.get("kCGSSessionOnConsoleKey") is True
        and user.get("kCGSessionLoginDoneKey") is True
        and user.get("kCGSSessionUserIDKey") == os.getuid()
        and not user.get("CGSSessionScreenIsLocked", False)
        for user in state["IOConsoleUsers"]
    )


def needs_desktop(item):
    """Mac WebKit pointer routing can depend on the active console even headless."""
    spec = getattr(item, "callspec", None)
    return item.get_closest_marker("desktop") is not None or (
        spec is not None
        and any(
            spec.params.get(key) == "webkit" for key in ("engine", "renderer")
        )
    )


class Collection:
    """Account for all parametrized cases, including any deselected by pytest."""

    def __init__(self, phase):
        self.phase = phase
        self.inventory = {}
        self.count = 0
        self.excluded = 0

    def pytest_collection_modifyitems(self, items):
        self.inventory = {
            item.nodeid: "desktop" if needs_desktop(item) else "headless"
            for item in items
        }
        if len(items) != len(self.inventory):
            raise ValueError("Duplicate test IDs")
        items[:] = [
            item for item in items if self.inventory[item.nodeid] == self.phase
        ]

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


def phase_paths(phase):
    """Locate the independent XML and completion receipt."""
    base = FULL_REPORT.with_name(f"client-{phase}")
    return base.with_suffix(".xml"), base.with_suffix(".json")


def stage_receipt(phase):
    """Check source and report identity before resuming a run."""
    report, stamp = phase_paths(phase)
    if not stamp.exists() or not report.exists():
        return None
    evidence = json.loads(stamp.read_text())
    if (
        evidence["phase"] != phase
        or evidence["tree"] != provenance()
        or evidence["digest"] != hashlib.sha256(report.read_bytes()).hexdigest()
    ):
        return None
    return evidence


def run_phase(phase):
    """Re-running a phase invalidates signing, never the other phase."""
    import pytest

    report, stamp = phase_paths(phase)
    STAMP.unlink(missing_ok=True)
    stamp.unlink(missing_ok=True)
    before = provenance()
    if phase == "desktop" and not desktop_available():
        raise SystemExit("Desktop pending: unlock the test session to resume")
    targets = (
        ["desktop-toolbar-test"]
        if phase == "desktop"
        else ["ui-format-lint", "ui-coverage-lint"]
    )
    status = subprocess.run(
        ["make", "-k", "-j1", *targets], cwd=ROOT
    ).returncode
    collection = Collection(phase)
    os.environ.pop("PYTEST_ADDOPTS", None)
    result = pytest.main(
        ["-q", "tests", "-o", "xfail_strict=true", f"--junitxml={report}"],
        plugins=[collection],
    )
    if status or result or collection.excluded:
        raise SystemExit(
            f"{phase} prerequisites exit {status}, pytest exit {result}, "
            f"deselected {collection.excluded}"
        )
    if phase == "desktop" and not desktop_available():
        raise SystemExit("Desktop session locked during testing")
    cases = list(ET.parse(report).iter("testcase"))
    if (
        not cases
        or len(cases) != collection.count
        or len(cases) != list(collection.inventory.values()).count(phase)
        or any(
            case.find(tag) is not None
            for case in cases
            for tag in ("skipped", "failure", "error")
        )
        or before != provenance()
    ):
        raise ValueError("Incomplete test run or changed client revision")
    stamp.write_text(
        json.dumps(
            dict(
                phase=phase,
                tree=before,
                inventory=collection.inventory,
                digest=hashlib.sha256(report.read_bytes()).hexdigest(),
            )
        )
    )
    print(f"{phase} passed with {len(cases)} tests")


def case_id(node):
    """Map a collected pytest ID to its JUnit case name."""
    path, name = node.split("::", 1)
    return (
        path.removesuffix(".py").replace("/", ".")
        + "."
        + name.replace("::", ".")
    )


def combine():
    """Only assemble complete disjoint reports for the same clean revision."""
    STAMP.unlink(missing_ok=True)
    before = provenance()
    combined = ET.Element("testsuites")
    inventory = None
    for phase in PHASES:
        evidence = stage_receipt(phase)
        if not evidence:
            raise ValueError(f"Missing or stale {phase} checks")
        if inventory is not None and evidence["inventory"] != inventory:
            raise ValueError("Mismatched test inventories")
        inventory = evidence["inventory"]
        suite = ET.parse(phase_paths(phase)[0]).getroot()
        actual = [
            case.attrib["classname"] + "." + case.attrib["name"]
            for case in suite.iter("testcase")
        ]
        expected = [
            case_id(node) for node, lane in inventory.items() if lane == phase
        ]
        if sorted(actual) != sorted(expected):
            raise ValueError(f"Mismatch in {phase} test cases")
        combined.extend(suite)
    if set(inventory.values()) != set(PHASES):
        raise ValueError("Incomplete client phases")
    ET.ElementTree(combined).write(FULL_REPORT, encoding="utf-8")
    receipt = full_receipt()
    if receipt["tests"] != len(inventory) or before != provenance():
        raise ValueError("Incomplete test run or changed client revision")
    STAMP.write_text(json.dumps(receipt))
    print(f"Full Mac suite passed with {len(inventory)} tests")


def run_full():
    """Resume missing phases in independent pytest processes."""
    STAMP.unlink(missing_ok=True)
    failed = []
    for phase in PHASES:
        if stage_receipt(phase):
            print(f"Reusing verified {phase} checks")
        elif subprocess.run(
            [sys.executable, __file__, phase], cwd=ROOT
        ).returncode:
            failed.append(phase)
    if failed:
        raise SystemExit("Incomplete client acceptance: " + ", ".join(failed))
    combine()


def require_pass():
    """Reject stale, filtered or UI-only runs before distribution signing."""
    if not (
        STAMP.exists()
        and FULL_REPORT.exists()
        and all(stage_receipt(phase) for phase in PHASES)
        and json.loads(STAMP.read_text()) == full_receipt()
    ):
        raise ValueError(
            "Run make client-acceptance on the clean signing revision"
        )


if __name__ == "__main__":
    if sys.argv[1:] == ["inventory"]:
        print("Server pages:", ", ".join(inventory()))
        print("Work views:", ", ".join(work_audit.VIEWS))
    elif (
        len(sys.argv) == 2
        and sys.argv[1] in PHASES
        and sys.platform == "darwin"
    ):
        run_phase(sys.argv[1])
    elif sys.argv[1:] == ["full"] and sys.platform == "darwin":
        run_full()
    elif sys.argv[1:] == ["stamp"] and sys.platform == "darwin":
        count = verify_tests(ROOT / ".build/ui-tests.xml")
        STAMP.write_text(json.dumps(provenance()))
        print(f"Mac UI acceptance passed with {count} browser checks")
    else:
        raise SystemExit("Expected inventory, headless, desktop, full or stamp")
