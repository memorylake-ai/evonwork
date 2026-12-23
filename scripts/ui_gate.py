"""Bind native and browser acceptance to the tree used to sign EvonWork."""

import json
import re
import subprocess
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

from ui_audit import PAGES

ROOT = Path(__file__).resolve().parents[1]
STAMP = ROOT / ".build/ui-passed.json"
TESTS = (
    "test_console_layout",
    "test_setup_browser",
    "test_ui_audit",
    "test_ui_gate",
)


def inventory():
    """Check that the route registry and the audited destinations agree."""
    app = (ROOT / "src/evoninfer/static/app.js").read_text()
    routes = app.split("const pages = {", 1)[1].split("};", 1)[0]
    names = re.findall(r"^  (\w+)(?=[:,])", routes, re.M)
    if sorted(names) != sorted(PAGES):
        raise ValueError("Every registered route needs a rendered check")
    return list(PAGES)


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
        raise ValueError("Failed or skipped UI case")
    names = {case.attrib["name"] for case in cases}
    required = {
        f"test_navigation_matrix[{engine}]" for engine in ("webkit", "chromium")
    }
    for module in TESTS:
        tests = (ROOT / f"tests/{module}.py").read_text()
        for name in re.findall(r"^def (test_\w+)\(", tests, re.M):
            if not any(actual.split("[")[0] == name for actual in names):
                raise ValueError(f"UI test missing from run: {name}")
    if not required <= names:
        raise ValueError("Both browser matrices are required")
    return len(cases)


def require_pass():
    """Reject a missing or stale signing prerequisite."""
    if not STAMP.exists() or json.loads(STAMP.read_text()) != provenance():
        raise ValueError(
            "Run make ui-lint on this clean Mac revision before signing"
        )


if __name__ == "__main__":
    if sys.argv[1:] == ["inventory"]:
        print("Server pages:", ", ".join(inventory()))
    elif sys.argv[1:] == ["stamp"] and sys.platform == "darwin":
        count = verify_tests(ROOT / ".build/ui-tests.xml")
        STAMP.write_text(json.dumps(provenance()))
        print(f"Mac UI acceptance passed with {count} browser checks")
    else:
        raise SystemExit("Expected inventory or macOS stamp")
