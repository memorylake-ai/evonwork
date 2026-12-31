"""Refuse incomplete test runs and changed signed captures."""

import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import ui_audit as audit  # noqa: E402
import ui_gate as gate  # noqa: E402


def test_missing_or_skipped_ui_cases(tmp_path):
    assert gate.inventory() == list(audit.PAGES)
    path = tmp_path / "results.xml"
    for content in (
        "",
        '<testcase name="test_one"><skipped/></testcase>',
        '<testcase name="test_one"><failure/></testcase>',
    ):
        path.write_text(f"<testsuite>{content}</testsuite>")
        with pytest.raises(ValueError):
            gate.verify_tests(path)


def test_review_binds_images_routes_and_installer():
    prior = dict(tag="v0.10.2", images={"work": {"sha256": "a" * 64}})
    checks = dict(
        navigation={
            name: dict(
                width=1280,
                height=810,
                controls=4,
                tested=2,
                issues=[],
                sha256="c" * 64,
            )
            for name in audit.PAGES
        },
        visual_diff=dict(
            baseline=prior["tag"],
            roles={
                "work": dict(previous="a" * 64, current="b" * 64, changed=10)
            },
        ),
    )
    receipt = dict(
        tag="v0.10.3",
        source="d" * 40,
        dmg_sha256="e" * 64,
        checks=checks,
        images={"work": {"sha256": "b" * 64}},
    )
    with pytest.raises(ValueError, match="Review"):
        audit.validate_review(receipt, prior)
    checks["reviewed_sha256"] = audit.review_digest(receipt)
    audit.validate_review(receipt, prior)
    receipt["dmg_sha256"] = "f" * 64
    with pytest.raises(ValueError, match="Review"):
        audit.validate_review(receipt, prior)
    checks["navigation"].pop("usage")
    with pytest.raises(ValueError, match="Incomplete"):
        audit.validate_review(receipt, prior)


def test_signing_requires_the_full_report_for_this_checkout(
    tmp_path, monkeypatch
):
    import json

    report = tmp_path / "client-tests.xml"
    stamp = tmp_path / "stamp.json"
    monkeypatch.setattr(gate, "FULL_REPORT", report)
    monkeypatch.setattr(gate, "STAMP", stamp)
    monkeypatch.setattr(gate, "ROOT", tmp_path)
    monkeypatch.setattr(gate, "TESTS", ())
    monkeypatch.setattr(gate, "provenance", lambda: dict(source="a" * 40))
    tests = tmp_path / "tests"
    tests.mkdir()
    (tests / "test_ui.py").touch()
    cases = "".join(
        f'<testcase classname="tests.test_ui" name="{name}[{engine}]"/>'
        for name in (
            "test_navigation_matrix",
            "test_work_matrix",
            "test_memory_work_client",
        )
        for engine in ("chromium", "webkit")
    )
    report.write_text(f"<testsuite>{cases}</testsuite>")
    stamp.write_text(json.dumps(gate.provenance()))
    with pytest.raises(ValueError, match="client-acceptance"):
        gate.require_pass()
    monkeypatch.setattr(gate, "stage_receipt", lambda phase: {"phase": phase})
    stamp.write_text(json.dumps(gate.full_receipt()))
    gate.require_pass()
    report.write_text(f"<testsuite>{cases} </testsuite>")
    with pytest.raises(ValueError, match="client-acceptance"):
        gate.require_pass()
    (tests / "test_new_feature.py").touch()
    with pytest.raises(ValueError, match="test_new_feature"):
        gate.full_receipt()


@pytest.mark.parametrize(
    "native, excluded, count", [(1, 0, 2), (0, 1, 2), (0, 0, 3)]
)
def test_partial_pytest_cannot_leave_a_signing_stamp(
    tmp_path, monkeypatch, native, excluded, count
):
    import os
    from types import SimpleNamespace

    stamp = tmp_path / "stamp.json"
    stamp.write_text("prior result")
    monkeypatch.setattr(gate, "STAMP", stamp)
    monkeypatch.setattr(gate, "FULL_REPORT", tmp_path / "tests.xml")
    monkeypatch.setattr(gate, "provenance", lambda: {})
    monkeypatch.setattr(
        gate.subprocess,
        "run",
        lambda *args, **kwargs: SimpleNamespace(returncode=native),
    )
    monkeypatch.setattr(gate, "full_receipt", lambda: dict(tests=2))
    monkeypatch.setenv("PYTEST_ADDOPTS", "-m 'not browser'")

    def run(args, plugins):
        assert "tests" in args and "PYTEST_ADDOPTS" not in os.environ
        plugins[0].pytest_deselected(range(excluded))
        plugins[0].pytest_collection_finish(SimpleNamespace(items=range(count)))
        gate.phase_paths("headless")[0].write_text("<testsuite/>")
        return 0

    monkeypatch.setattr(pytest, "main", run)
    with pytest.raises((SystemExit, ValueError), match="deselected|Incomplete"):
        gate.run_phase("headless")
    assert not stamp.exists()


def test_locked_session_defers_only_desktop(tmp_path, monkeypatch):
    from types import SimpleNamespace

    stamp = tmp_path / "ready"
    monkeypatch.setattr(gate, "STAMP", stamp)
    monkeypatch.setattr(gate, "FULL_REPORT", tmp_path / "client.xml")
    monkeypatch.setattr(gate, "desktop_available", lambda: False)
    monkeypatch.setattr(gate, "provenance", lambda: {"source": "a" * 40})
    stamp.touch()
    with pytest.raises(SystemExit, match="Desktop pending"):
        gate.run_phase("desktop")
    assert not stamp.exists()
    calls = []

    def run(cmd, **kwargs):
        calls.append(cmd[-1])
        return SimpleNamespace(returncode=int(cmd[-1] == "desktop"))

    monkeypatch.setattr(gate.subprocess, "run", run)
    with pytest.raises(SystemExit, match="desktop"):
        gate.run_full()
    assert calls == ["headless", "desktop"]


def test_independent_receipts_require_both_inventories(tmp_path, monkeypatch):
    import hashlib
    import json

    stamp = tmp_path / "ready"
    monkeypatch.setattr(gate, "STAMP", stamp)
    monkeypatch.setattr(gate, "FULL_REPORT", tmp_path / "combined.xml")
    tree = {"source": "a" * 40}
    monkeypatch.setattr(gate, "provenance", lambda: tree)
    monkeypatch.setattr(gate, "full_receipt", lambda: {"tests": 2})
    inventory = {f"tests/test_a.py::test_{p}": p for p in gate.PHASES}

    def save(phase, name):
        report, receipt = gate.phase_paths(phase)
        report.write_text(
            f'<testsuites><testsuite><testcase classname="tests.test_a" name="test_{name}"/></testsuite></testsuites>'
        )
        receipt.write_text(
            json.dumps(
                dict(
                    tree=tree,
                    phase=phase,
                    inventory=inventory,
                    digest=hashlib.sha256(report.read_bytes()).hexdigest(),
                )
            )
        )

    save("headless", "headless")
    with pytest.raises(ValueError, match="stale desktop"):
        gate.combine()
    save("desktop", "headless")
    with pytest.raises(ValueError, match="Mismatch"):
        gate.combine()
    save("desktop", "desktop")
    gate.run_full()
    gate.require_pass()
    gate.phase_paths("desktop")[0].write_text("changed")
    assert gate.stage_receipt("desktop") is None
    with pytest.raises(ValueError, match="client-acceptance"):
        gate.require_pass()
    assert gate.stage_receipt("headless")
    tree["source"] = "b" * 40
    assert gate.stage_receipt("headless") is None


@pytest.mark.parametrize(
    "locked,owner,expected",
    [(False, 42, True), (True, 42, False), (False, 43, False)],
)
def test_only_current_unlocked_console_is_eligible(
    monkeypatch, locked, owner, expected
):
    import plistlib

    session = dict(
        kCGSSessionOnConsoleKey=True,
        kCGSessionLoginDoneKey=True,
        kCGSSessionUserIDKey=owner,
        CGSSessionScreenIsLocked=locked,
    )
    monkeypatch.setattr(gate.os, "getuid", lambda: 42)
    monkeypatch.setattr(
        gate.subprocess,
        "check_output",
        lambda *a, **kw: plistlib.dumps(dict(IOConsoleUsers=[session])),
    )
    assert gate.desktop_available() is expected
