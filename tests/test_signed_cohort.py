"""Offline contract for the restricted Mac's one-shot first-call job."""

import os
import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import signed_cohort as job  # noqa: E402


@pytest.mark.parametrize("interrupted", [False, True])
def test_restricted_cohort_only_runs_the_provisioned_image_once(
    tmp_path, monkeypatch, interrupted
):
    """Preserve failed and complete outcomes and never retry a scored job."""
    installer = dict(tag="v0.12.0", source="a" * 40, sha256="b" * 64)
    plan = dict(
        **{
            key: "offline protocol test"
            for key in job.journal.FIELDS
            if key != "workload"
        },
        installer=installer,
        origin="prospective",
        workload="mac16-lts-first-call-v1",
        inputs=job.INPUTS,
        command=["iq1-tools", "{output}"],
    )
    study = tmp_path / "study"
    study.mkdir()
    monkeypatch.setattr(job, "check_idle", lambda: None)
    monkeypatch.setattr(job.tool_accuracy, "cohort", lambda: range(200))
    monkeypatch.setattr(
        job.screen_split_catalogs, "negatives", lambda: range(30)
    )
    for path in job.INPUTS.values():
        if path.startswith("scripts/") or path == "source.json":
            continue
        local = tmp_path / (
            path.split("}/")[-1] if path.startswith("${") else path
        )
        if path in ("${EVON_IMAGE}", "${EVON_UPSTREAM}", "${EVON_PERFORMANCE}"):
            continue
        local.parent.mkdir(parents=True, exist_ok=True)
        local.write_text("fixture")
    for name in ("client.dmg", "server.audit", "performance.json"):
        (tmp_path / name).write_text("offline")
    installer["sha256"] = job.journal.sha(tmp_path / "client.dmg")
    job.journal.save(study / "plan.json", plan)
    monkeypatch.setattr(job.hardware, "sample", lambda: {})
    monkeypatch.setattr(job.hardware, "os_build", lambda: "test")
    host = dict(chip="Apple M1 Pro", gpu_cores=14, ram_bytes=16 << 30)
    monkeypatch.setattr(job.hardware, "identity", lambda: host)
    monkeypatch.setattr(job.perf_host, "sample", lambda: None)
    monkeypatch.setattr(job.perf_host, "interval", lambda *a: None)
    monkeypatch.setattr(os, "environ", os.environ.copy())
    calls = []

    def fake(output):
        calls.append(output)
        if interrupted:
            job.journal.save(output, {"tools": []})
            raise RuntimeError("Interrupted")
        job.journal.save(
            output,
            dict(
                installer=installer,
                host=host,
                tools=[{}] * 200,
                negatives=[{}] * 30,
            ),
        )

    monkeypatch.setattr(job.measure_lts_tools, "collect", fake)

    def run(record):
        job.collect_once(
            tmp_path, record, tmp_path, tmp_path / "client.dmg", tmp_path
        )

    with pytest.raises(ValueError, match="Wrong installer"):
        run(dict(installer, source="c" * 40))
    for change in [
        dict(command=["other", "{output}"]),
        dict(inputs=dict(job.INPUTS, image="/tmp/other")),
    ]:
        with monkeypatch.context() as ctx:
            ctx.setattr(
                job.journal,
                "read_plan",
                lambda *a, change=change, **kw: plan | change,
            )
            with pytest.raises(ValueError, match="Wrong installer"):
                run(installer)
    pins = dict(commit=installer["source"], files={})
    job.journal.save(tmp_path / "source.json", pins)
    with pytest.raises(ValueError, match="Collector scripts"):
        run(installer)
    pins["files"] = {
        path: job.journal.sha(Path(job.__file__).resolve().parents[1] / path)
        for path in job.INPUTS.values()
        if path.startswith("scripts/")
    }
    job.journal.save(tmp_path / "source.json", pins)
    assert not calls
    if interrupted:
        with pytest.raises(RuntimeError, match="Interrupted"):
            run(installer)
    else:
        run(installer)
    with pytest.raises(ValueError, match="already exists"):
        run(installer)
    assert len(calls) == 1
    status, digest = job.journal.read_receipt(
        calls[0].parent, plan, job.journal.sha(study / "plan.json")
    )
    assert status == ("failed" if interrupted else "complete")
    if not interrupted:
        assert digest == job.journal.sha(calls[0])
    assert job.journal.load(calls[0].parent / "receipt.json")[
        "case_sha256"
    ] == job.journal.sha(calls[0])
