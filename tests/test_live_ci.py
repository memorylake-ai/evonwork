"""Keep PR code off the paired Macs and reject replayed or incomplete evidence."""

import json
import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import ci_performance_report as report  # noqa: E402
import live_ci as live  # noqa: E402
import live_mac_pair as pair  # noqa: E402


def run():
    return dict(
        id=12,
        run_attempt=2,
        status="in_progress",
        path=".github/workflows/quality.yml",
        repository=dict(full_name=live.REPO),
        head_sha="a" * 40,
        event="pull_request",
        actor=dict(id=live.OWNER),
        triggering_actor=dict(id=live.OWNER),
        head_branch="pr",
        head_repository=dict(full_name=live.REPO),
    )


def test_approval_and_waiting_step_are_both_required(monkeypatch):
    approvals = []
    step = dict(name=live.STEP, status="in_progress")
    jobs = [
        dict(
            name="performance-report / evidence",
            status="in_progress",
            steps=[step],
        )
    ]
    monkeypatch.setattr(
        live,
        "api",
        lambda path: dict(jobs=jobs) if path.endswith("/jobs") else approvals,
    )
    r = run()
    assert not live.request(r)
    approvals.append(
        dict(
            state="approved",
            user={"id": 123},
            environments=[dict(name="owner-approval")],
        )
    )
    assert not live.request(r)
    approvals[0]["user"]["id"] = live.OWNER
    assert live.request(r)
    approvals.clear()
    r.update(event="push", head_branch="main")
    assert live.request(r)
    step["status"] = "completed"
    assert not live.request(r)


def test_replay_requires_current_run_start_and_attempt(tmp_path, monkeypatch):
    record = json.loads((report.PUBLIC / "releases/v0.11.1.json").read_bytes())
    ledger = json.loads(
        next(
            (
                report.ROOT
                / "docs/performance/experiments/ci-live-iq1/attempts"
            ).glob("*/cases.json")
        ).read_bytes()
    )
    payload = dict(
        run="mac-iq1/12/2",
        head="a" * 40,
        cohort=["mac-iq1/12/2"],
        started_at="2026-12-28T00:00:00Z",
        machines={pair.M2: ledger},
        errors=[],
    )
    path = tmp_path / "live.json"
    path.write_text(json.dumps(payload))
    monkeypatch.setenv("GITHUB_RUN_ID", "12")
    monkeypatch.setenv("GITHUB_RUN_ATTEMPT", "2")
    monkeypatch.delenv("GITHUB_STEP_SUMMARY", raising=False)
    monkeypatch.setattr(report, "current_release", lambda: record)
    report.generate(tmp_path, live=path)
    actual = json.loads((tmp_path / "performance.json").read_bytes())
    assert actual["status"] == "Live · M2 Max only"
    assert (
        actual["machines"][pair.M2]["cases"]["agent"]["increment"]["new_input"]
        == 1024
    )
    with pytest.raises(ValueError):
        report.generate(tmp_path, record["tag"], live=path)
    with pytest.raises(ValueError):
        live.verify(record, payload, "12", "3")
    payload["started_at"] = "2026-12-29T00:00:00Z"
    with pytest.raises(ValueError):
        live.verify(record, payload, "12", "2")


def test_never_follow_arbitrary_status_url(monkeypatch):
    row = dict(
        context=live.context(run()),
        creator=dict(id=live.OWNER),
        target_url="https://example.com/unknown",
    )
    monkeypatch.setattr(live, "api", lambda path: [row])
    with pytest.raises(ValueError, match="ledger URL"):
        live.fetch(run())
    row["creator"]["id"] = 0
    assert live.fetch(run()) is None
