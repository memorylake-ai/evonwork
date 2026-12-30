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
    monkeypatch.setattr(gate, "native_checks", lambda: native)
    monkeypatch.setattr(gate, "full_receipt", lambda: dict(tests=2))
    monkeypatch.setenv("PYTEST_ADDOPTS", "-m 'not browser'")

    def run(args, plugins):
        assert "tests" in args and "PYTEST_ADDOPTS" not in os.environ
        plugins[0].pytest_deselected(range(excluded))
        plugins[0].pytest_collection_finish(SimpleNamespace(items=range(count)))
        return 0

    monkeypatch.setattr(pytest, "main", run)
    with pytest.raises((SystemExit, ValueError), match="deselected|Incomplete"):
        gate.run_full()
    assert not stamp.exists()
