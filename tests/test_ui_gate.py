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
