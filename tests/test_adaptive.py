"""Safety, accuracy and evidence boundaries for local profile selection."""

import json

import pytest
from test_studio import login

from evoninfer import (
    adaptive,
    datasets,
    evaluation,
    selfcheck,
    setup_plan,
    setup_runtime,
)


@pytest.fixture
def local(system, monkeypatch):
    store = system.store
    store.set("local_endpoint", system.url)
    monkeypatch.setattr(
        setup_plan.hardware,
        "identity",
        lambda: dict(
            chip="Apple M2 Max",
            arch="arm64",
            os="macOS 26.6.2",
            ram_bytes=96 << 30,
            gpu_cores=38,
        ),
    )
    monkeypatch.setattr(setup_plan.memory, "pressure", lambda: 1)
    monkeypatch.setattr(
        setup_runtime,
        "installation",
        lambda: dict(
            available=True,
            minimum="15.0",
            dependencies=False,
            gguf_available=True,
            sparse_rows=True,
        ),
    )
    return store, system.studio.connection


def test_tuning_uses_repeated_matched_clean_runs_and_reverts(local):
    store, conn = local
    facts = setup_plan.overview(store)
    plan = setup_plan.review(store, conn, {"intent": "serve"}, facts)
    adaptive.configure(store, "enable")

    def read():
        return adaptive.advise(store, conn, facts, plan)

    options = read()["options"]
    assert len(options) == 4
    suite = datasets.get(store, "agent-tools")
    scope = adaptive._scope(
        store, facts["host"], plan["choice"], store.setting(adaptive.KEY)
    )

    def add(index, times, passed=True):
        store.record(
            "runs",
            dict(
                id=str(len(store.rows("runs"))),
                status="complete",
                effort="off",
                tuning=dict(scope=scope, recipe=options[index]["recipe"]),
                digest=datasets.checksum(suite),
                cases=[
                    dict(id=case["id"], passed=passed, elapsed_ms=t)
                    for case, t in zip(suite["cases"], times, strict=True)
                ],
            ),
        )

    for _ in range(2):
        add(0, [100] * 4)
        add(2, [20, 20, 20, 101])
        add(3, [96] * 4)
    add(1, [80] * 4)
    assert read()["winner"] is None
    add(1, [80] * 4)
    assert read()["winner"] == 1
    adaptive.configure(store, "freeze")
    assert read()["winner"] is None
    adaptive.configure(store, "enable")
    assert read()["winner"] == 1
    facts["pressure"] = "Critical"
    assert not read()["options"]
    facts["pressure"] = "Normal"
    plan["choice"]["context"] //= 2
    assert read()["winner"] is None
    plan["choice"]["context"] *= 2
    add(1, [60] * 4, False)
    assert read()["winner"] is None
    adaptive.configure(store, "reset")
    adaptive.configure(store, "enable")
    assert all(row["repeats"] == 0 for row in read()["options"])


def test_authenticated_preflight_and_local_policy(system, local):
    store, conn = local
    with login(system) as client:
        result = client.post(
            "/api/setup/selfcheck",
            json={
                "variant": "MLX Q4",
                "total_mib": 12288,
                "source_folder": str(store.path.parent),
            },
        ).json()
        assert result["status"] == "fail"
        assert system.key not in json.dumps(result)
        assert str(store.path.parent) not in json.dumps(result)
        assert result["checks"][-1]["status"] == "skipped"
        assert client.get("/api/setup").json()["reports"][0] == result
        summary = client.get("/api/setup/reports").json()
        assert summary["reports"] == [result] and not summary["running"]
        assert str(store.path.parent) not in json.dumps(summary)
        assert (
            client.post(
                "/api/setup/reports", json={"intent": "serve"}
            ).status_code
            == 400
        )
        assert store.setting("setup_job", None) is None
        assert client.post(
            "/api/setup/adaptive", json={"choice": {}, "action": "enable"}
        ).json()["enabled"]
        conn.configure("https://example.org/v1", "s" * 32)
        assert client.get("/api/setup/reports").status_code == 403
        for path in ("selfcheck", "adaptive", "reports"):
            assert client.post("/api/setup/" + path, json={}).status_code == 403


def test_only_verified_local_full_suite_collects_evidence(system, local):
    store, conn = local
    choice = setup_plan.review(store, conn, {"intent": "serve"})["choice"]
    info = conn.request("/nano/diagnostics")
    saved = dict(
        choice=choice,
        endpoint=system.url,
        settings_revision=0,
        build_id=adaptive.build_id(),
        result={"runtime_id": info["runtime_id"]},
    )
    store.set("setup_last_ready", saved)
    adaptive.configure(store, "enable")
    runs = evaluation.Runs(store, *conn.credentials())

    def trial(count):
        runs.start("agent-tools", limit=count)
        runs.thread.join(8)
        result = store.rows("runs")[0]
        assert result["status"] == "complete"
        return result

    assert "tuning" not in trial(1)
    with login(system) as client:
        response = client.post(
            "/api/setup/calibrate", json={"suite": "agent-tools"}
        )
        assert response.status_code == 200
        system.studio.runner.thread.join(8)
        run = store.get("runs", response.json()["id"])
        assert run["status"] == "complete" and run["total"] == 4
        assert (
            client.post(
                "/api/setup/calibrate", json={"suite": "aider-python"}
            ).status_code
            == 400
        )
    assert run["tuning"]["recipe"]["variant"] == "MLX Q4"
    assert system.key not in json.dumps(run["tuning"])
    store.set("adaptive_live_failure", True)
    assert adaptive.observe(store, conn.credentials(), run) is None
    store.set("adaptive_live_failure", False)
    saved["result"]["runtime_id"] = "restarted"
    store.set("setup_last_ready", saved)
    assert adaptive.observe(store, conn.credentials(), run) is None
    assert (
        adaptive.observe(store, ("https://example.org/v1", system.key), run)
        is None
    )


def test_history_and_checkpoint_validation(local):
    store, conn = local
    for _ in range(11):
        receipt = selfcheck.preflight(
            store, conn, {"variant": "MLX Q4", "prefix_first_tokens": 512}
        )
    reports = store.setting(selfcheck.HISTORY)
    assert len(reports) == 10 and reports[0] == receipt
    assert receipt["selection"]["prefix_first_tokens"] == 512
    invalid = selfcheck.preflight(
        store, conn, {"library": "/nonexistent-private-library"}
    )
    assert invalid["status"] == "fail"
    assert "nonexistent-private-library" not in json.dumps(invalid)
    for value in (0, True, 511, 512.0):
        with pytest.raises(ValueError, match="checkpoint"):
            setup_plan.review(
                store,
                conn,
                {
                    "variant": "MLX Q4",
                    "intent": "serve",
                    "prefix_first_tokens": value,
                },
            )


def test_iq1_observation_binds_package_and_worker(local, monkeypatch):
    store, conn = local
    adaptive.configure(store, "enable")
    suite = datasets.get(store, "agent-tools")
    run = dict(
        dataset="agent-tools",
        effort="off",
        digest=datasets.checksum(suite),
        total=len(suite["cases"]),
    )
    variant = adaptive.paged_model.VARIANT
    profile = dict(
        gguf_variant=variant,
        weight_release=None,
        kernel="metal",
        prompt_microbatch=128,
    )
    info = dict(
        runtime_id="a",
        model=adaptive.config.MODEL,
        engine_profile=profile.copy(),
        worker_pid=123,
        worker_starts=1,
    )
    monkeypatch.setattr(adaptive.Connection, "request", lambda *a, **k: info)
    saved = dict(
        endpoint=conn.credentials()[0],
        settings_revision=0,
        build_id=adaptive.build_id(),
        result=dict(runtime_id="a", profile=profile),
        choice=dict(
            variant=variant,
            context=32768,
            slots=1,
            total_mib=12288,
            kernel="auto",
        ),
    )

    def observe():
        store.set("setup_last_ready", saved)
        return adaptive.observe(store, conn.credentials(), run)

    stock = observe()
    assert stock
    info["worker_starts"] += 1
    assert observe()["instance"] != stock["instance"]
    del info["engine_profile"]["weight_release"]
    assert observe() is None
    release = "iq1-research-v1"
    info["engine_profile"]["weight_release"] = release
    assert observe() is None
    saved["choice"]["weight_release"] = release
    assert observe() is None
    profile["weight_release"] = release
    refit = observe()
    assert refit and refit["recipe"] != stock["recipe"]
    info["worker_pid"] = None
    assert observe() is None


def test_iq1_advice_separates_final_weights_and_resolves_auto(
    local, monkeypatch
):
    store, conn = local
    adaptive.configure(store, "enable")
    facts = setup_plan.overview(store)
    facts.update(paged_metal=True, sparse_rows=True)
    variant = adaptive.paged_model.VARIANT
    plan = dict(
        choice=dict(variant=variant, context=32768, slots=1, total_mib=12288),
        suggested=dict(hardware_profile=dict(variant=variant)),
    )

    def review(store, conn, choice, facts):
        if choice["kernel"] == "auto" and not choice.get("prompt_batch"):
            choice = dict(choice, kernel="cold-32k")
        return dict(choice=choice, admission_blocks=[])

    monkeypatch.setattr(setup_plan, "review", review)
    suite = datasets.get(store, "agent-tools")
    scope = adaptive._scope(
        store, facts["host"], plan["choice"], store.setting(adaptive.KEY)
    )

    def advise():
        return adaptive.advise(store, conn, facts, plan)

    proposals = [o["recipe"] for o in advise()["options"]]

    def add(index, refit=False, passed=True, legacy=False):
        choice = review(store, conn, plan["choice"] | proposals[index], facts)[
            "choice"
        ]
        if refit:
            choice["weight_release"] = "iq1-research-v1"
        recipe = adaptive._recipe(choice)
        if legacy:
            recipe = {k: v for k, v in recipe.items() if k in proposals[index]}
        key = str(len(store.rows("runs")))
        store.record(
            "runs",
            dict(
                id=key,
                status="complete",
                effort="off",
                digest=datasets.checksum(suite),
                tuning=dict(scope=scope, recipe=recipe, instance=key),
                cases=[
                    dict(
                        id=c["id"],
                        passed=passed,
                        elapsed_ms=80 if index else 100,
                    )
                    for c in suite["cases"]
                ],
            ),
        )

    for index in [0, 1]:
        add(index)
        add(index, refit=True)
        add(index, legacy=True)
    assert [o["repeats"] for o in advise()["options"][:2]] == [1, 1]
    for index in [0, 1]:
        add(index, refit=True, passed=False)
        add(index)
    assert advise()["winner"] == 1
    plan["choice"]["weight_release"] = "iq1-research-v1"
    assert advise()["winner"] is None
