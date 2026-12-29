"""Profiles must not depend on idle inference or exclusive use of the console."""

import time
from concurrent.futures import ThreadPoolExecutor

import pytest
from test_model_transfer import CHUNK, SPAN
from test_model_transfer import mirror as _mirror
from test_studio import login

from evoninfer import (
    profiles,
    setup,
    setup_plan,
    setup_runtime,
    setup_transfers,
)
from evoninfer.http import RequestError

mirror_fixture = _mirror


def local_mac(system, monkeypatch, ram=32, *, lts=False):
    system.store.set("local_endpoint", system.url)
    monkeypatch.setattr(
        setup_plan.hardware,
        "identity",
        lambda: dict(
            arch="arm64",
            os="macOS 26.6.2",
            chip="Apple M2 Max",
            gpu_cores=38,
            ram_bytes=ram << 30,
        ),
    )
    monkeypatch.setattr(
        setup_runtime,
        "installation",
        lambda: dict(
            available=not lts,
            engine_provider="evonmaxinfer" if lts else None,
            gguf_available=True,
            sparse_rows=True,
            reader_features={}
            if lts
            else dict(compact=True, prefill=True, feedback=True),
            minimum="15.0",
            dependencies=False,
        ),
    )
    monkeypatch.setattr(setup_plan.memory, "pressure", lambda: 1)
    return system.studio.setup


def request(owner, choice, name="Daily", action="save"):
    plan = setup_plan.review(owner.store, owner.connection, choice)
    return dict(
        action=action,
        name=name,
        choice=plan["choice"],
        token=plan["profile_token"],
        approved=plan["download"],
    )


def until(lib, expected, timeout=12):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        job = lib.snapshot()["downloads"][-1]
        if job["state"] == expected:
            return job
        time.sleep(0.025)
    pytest.fail(str(job))


def test_shared_download_preserves_live_engine_and_weights(
    system, monkeypatch, mirror_fixture
):
    owner = local_mac(system, monkeypatch)
    lib = owner.library
    mirror = mirror_fixture
    mirror.delay = 0.04
    files = mirror.add("GGUF UD-IQ1_S", [6 * SPAN, 5 * SPAN])
    choice = dict(
        intent="serve",
        variant="GGUF UD-IQ1_S",
        total_mib=12288,
        download_workers=3,
    )
    old = dict(choice={"variant": "GGUF UD-IQ2_XXS"})
    owner.store.set("setup_last_ready", old)
    with login(system) as client:
        create = request(owner, choice, action="prepare")
        assert (
            client.post("/api/setup/profiles", json=create).status_code == 200
        )
        until(lib, "running")
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            stats = lib.snapshot()["downloads"][0]["transfer"]
            if stats["connections"] == 3 and stats["bytes_per_second"]:
                break
            time.sleep(0.04)
        assert stats["connections"] == 3 and len(stats["files"]) == 2
        assert (
            stats["bytes_per_second"] > 0 and stats["seconds_left"] is not None
        )
        assert stats["received"] == sum(f["done"] for f in stats["files"])
        assert owner.connection.request("/v1/models")["data"]
        result = owner.connection.request(
            "/v1/chat/completions",
            "POST",
            dict(
                model="qwen4-35b-a3b",
                messages=[dict(role="user", content="hello")],
                max_tokens=8,
            ),
        )
        assert result["choices"][0]["message"]["content"]
        with owner._lock():
            clone = lib.command(request(owner, choice, "Second", "prepare"))
            assert len(clone["library"]["downloads"]) == 1
            assert len(clone["library"]["items"]) == 2
        job = clone["library"]["downloads"][0]
        lib.command(dict(action="pause", id=job["id"]))
        paused = until(lib, "paused")
        assert paused["transfer"]["connections"] == 0
        assert paused["transfer"]["received"] > 0
        lib.command(dict(action="resume", id=job["id"]))
        done = until(lib, "ready")
        assert done["transfer"]["received"] < sum(f["size"] for f in files)
        assert all(f["stage"] == "Verified" for f in done["transfer"]["files"])
        saved = lib.snapshot()
        assert all(i["prepared"] for i in saved["items"])
        assert saved["notices"][-1]["id"] == job["id"]
        assert "binding" not in saved["downloads"][0]
        for i in saved["items"]:
            lib.command(
                dict(action="delete", id=i["id"], revision=i["revision"])
            )
        assert not lib.read()["items"]
        for f in files:
            assert (
                mirror.root / choice["variant"] / f["path"]
            ).read_bytes() == mirror.payloads[f["path"]]
        assert owner.store.setting("setup_last_ready") == old
        assert owner.status() is None
        assert owner.connection.request("/v1/models")["data"]


def test_profile_edits_are_versioned_and_private(system, monkeypatch):
    owner = local_mac(system, monkeypatch)
    create = request(owner, dict(intent="serve", workload="agent"))
    lib = owner.library
    item = lib.command(create)["library"]["items"][0]
    change = dict(create, id=item["id"], revision=1, name="Renamed")
    lib.command(change)
    for command in (change, dict(action="delete", id=item["id"], revision=1)):
        with pytest.raises(RequestError, match="edited elsewhere"):
            lib.command(command)
    for name in ("", " \n", "x" * 65, "renamed"):
        with pytest.raises(ValueError):
            lib.command(dict(create, name=name))
    with pytest.raises(RequestError):
        lib.command(dict(create, name="Stale", token="wrong"))
    with ThreadPoolExecutor(max_workers=4) as pool:
        list(
            pool.map(
                lambda n: lib.command(dict(create, name=f"P{n}")), range(8)
            )
        )
    assert len(profiles.Library(owner).read()["items"]) == 9
    owner.store.set("local_endpoint", "http://127.0.0.1:1/v1")
    with login(system) as c:
        assert c.get("/api/setup/profiles").status_code == 403
        assert c.post("/api/setup/profiles", json=create).status_code == 403


def test_transfer_rate_ignores_local_and_resumed_bytes(monkeypatch):
    now = 100
    monkeypatch.setattr(setup_transfers.time, "monotonic", lambda: now)
    meter = setup_transfers.Meter(
        [
            dict(
                name="Test",
                files=[
                    dict(path="part", size=1000, partial=200),
                    dict(path="local", source="disk", size=4000),
                ],
            )
        ]
    )
    meter.observe(0, "part", "Downloading", 200, 0, 1, False)
    meter.observe(0, "local", "Verified", 4000, 0, 0, True)
    now += 2
    meter.observe(0, "part", "Downloading", 400, 200, 2, False)
    assert meter.snapshot()["bytes_per_second"] == 100
    assert meter.snapshot()["seconds_left"] == 6
    now += 7
    assert meter.snapshot()["bytes_per_second"] is None
    assert meter.snapshot("paused")["connections"] == 0


def test_toolbar_identifies_only_the_verified_running_profile(
    system, monkeypatch
):
    owner = local_mac(system, monkeypatch)
    choice = dict(context=32768)
    monkeypatch.setattr(
        system.api, "stop_engine", lambda *_: None, raising=False
    )
    with login(system) as client:

        def summary():
            return client.get("/api/local-server").json()

        initial = summary()
        assert not initial["has_profiles"]
        with owner.library.edit() as library:
            library["items"].append(dict(id="a", name="Agent", choice=choice))
        ready = dict(
            profile_id="a",
            launch_fingerprint="previous",
            choice=choice,
            endpoint=system.url,
            result=dict(runtime_id=initial["runtime_id"]),
        )
        system.store.set("setup_last_ready", ready)
        live = summary()
        assert live["has_profiles"] and live["can_switch"]
        assert (live["profile_id"], live["profile_name"]) == ("a", "Agent")
        system.store.set(
            "setup_last_ready", ready | dict(launch_fingerprint=None)
        )
        assert not summary()["can_switch"]
        for stale in (
            dict(result=dict(runtime_id="previous")),
            dict(endpoint="other"),
        ):
            system.store.set("setup_last_ready", ready | stale)
            unknown = summary()
            assert not unknown["can_switch"]
            assert "profile_id" not in unknown and "profile_name" not in unknown


def test_switch_rejects_stale_owner_and_restores_verified_profile(
    system, monkeypatch, mirror_fixture
):
    owner = local_mac(system, monkeypatch)
    mirror = mirror_fixture
    variant = "GGUF UD-IQ1_S"
    file = mirror.add(variant, [CHUNK])[0]
    folder = mirror.root / variant
    folder.mkdir(parents=True)
    (folder / file["path"]).write_bytes(mirror.payloads[file["path"]])
    running = [True]
    monkeypatch.setattr(setup_runtime, "occupied", lambda port: running[0])
    old_choice = dict(
        variant=variant, context=8192, total_mib=12288, intent="serve"
    )
    first = setup_plan.review(owner.store, owner.connection, old_choice)
    old = dict(
        choice=first["choice"],
        result={"runtime_id": "live"},
        endpoint=system.url,
        launch_fingerprint=first["launch_fingerprint"],
    )
    owner.store.set("setup_last_ready", old)
    create = request(owner, dict(old_choice, context=16384))
    key = owner.library.command(create)["saved"]
    command = dict(
        choice=create["choice"],
        token=setup_plan.review(
            owner.store, owner.connection, create["choice"]
        )["token"],
        accept_trial=True,
        profile_id=key,
    )
    with pytest.raises(RequestError):
        owner.start(dict(command, switch_runtime="stale"))
    with owner.library.edit() as library:
        item = library["items"][0]
        revision = item["revision"]
        assert not item.get("prepared")
    switch = dict(command, switch_runtime="live", profile_revision=revision)
    with pytest.raises(RequestError, match="changed or needs files"):
        owner.start(switch)
    with owner.library.edit() as library:
        library["items"][0]["prepared"] = True
    with pytest.raises(RequestError, match="changed or needs files"):
        owner.start(dict(switch, profile_revision=revision + 1))
    calls = []

    def stop(conn, rid):
        assert rid == "live"
        assert owner.startup_status({}, True)["stage"] == "Waiting for idle"
        if not calls:
            calls.append("busy")
            raise RequestError("Busy", 409, "engine_busy")
        calls.append("idle")
        running[0] = False

    def launch(plan, *args):
        assert not running[0]
        calls.append(plan["choice"]["context"])
        progress = owner.startup_status({}, False)
        assert progress["state"] == "starting" and progress["switching"]
        if calls[-1] == 16384:
            assert progress["stage"] == "Starting engine"
            raise ValueError("Simulated startup failure")
        assert progress["stage"] == "Restoring previous profile"
        assert owner.status()["state"] == "running"
        running[0] = True
        return owner.background

    monkeypatch.setattr(setup, "request_stop", stop)
    monkeypatch.setattr(owner, "_launch", launch)
    monkeypatch.setattr(
        owner.background, "status", lambda: dict(installed=False, loaded=True)
    )
    monkeypatch.setattr(
        setup.startup, "background_exited", lambda policy: False
    )
    monkeypatch.setattr(
        setup.selfcheck,
        "startup_result",
        lambda *a: dict(runtime_id="restored"),
    )
    monkeypatch.setattr(
        setup.selfcheck,
        "record",
        lambda *a, **kw: dict(status="pass", id="report"),
    )
    owner.start(switch)
    owner.thread.join(6)
    assert calls == ["busy", "idle", 16384, 8192]
    assert owner.status()["recovery"] == "restored"
    assert owner.startup_status({}, True, "restored")["recovery"] == "restored"
    assert owner.startup_status({}, True, "unrelated") is None
    assert owner.status()["state"] == "failed"
    assert (
        owner.store.setting("setup_last_ready")["result"]["runtime_id"]
        == "restored"
    )
    assert not owner.library.read()["items"][0].get("verified")


def test_real_stop_propagates_busy_reason(system, monkeypatch):
    def stop(rid):
        assert rid == "running"
        raise RequestError("Wait for active requests", 409, "engine_busy")

    owner = local_mac(system, monkeypatch)
    monkeypatch.setattr(system.api, "stop_engine", stop, raising=False)
    with pytest.raises(RequestError) as busy:
        setup.request_stop(owner.connection, "running")
    assert busy.value.code == "engine_busy"


@pytest.mark.parametrize("ram", [16, 32, 64, 96])
def test_next_next_matches_hardware(system, monkeypatch, ram):
    owner = local_mac(system, monkeypatch, ram, lts=True)
    facts = setup_plan.overview(owner.store)
    choice = dict(
        intent="serve",
        variant=facts["recommended"],
        weight_release=facts["recommended_release"],
        total_mib=facts["budget_mib"],
        workload="agent",
    )
    plan = setup_plan.review(owner.store, owner.connection, choice)
    assert plan["engine_provider"] == "evonmaxinfer"
    assert plan["choice"]["variant"] == "GGUF UD-IQ1_S"
    assert plan["choice"]["weight_release"] == "iq1-research-v1"
    assert not plan["choice"]["draft"]
    assert plan["choice"]["context"] == 32768
    assert plan["choice"]["slots"] == 1
    assert plan["budget"] == ram * 3 // 4 << 30
    assert not set(plan["block_reasons"]) - {7}, plan["blocks"]
    lib = owner.library
    item = lib.command(request(owner, choice))["library"]["items"][0]
    default = dict(action="default", id=item["id"], revision=1)
    with pytest.raises(ValueError, match="verify"):
        lib.command(default)
    lib.verified(item["id"], item["choice"], {}, plan["launch_fingerprint"])
    assert lib.command(default)["library"]["default"] == item["id"]
    other = request(owner, dict(item["choice"], download_workers=2))
    assert not lib.command(dict(other, id=item["id"], revision=1))["library"][
        "default"
    ]


def test_delete_does_not_resurrect_quick_start(system, monkeypatch):
    owner = local_mac(system, monkeypatch)
    result = owner.library.command(
        request(owner, dict(intent="serve", variant="GGUF UD-IQ1_S"))
    )
    item = result["library"]["items"][0]
    owner.store.set(
        "setup_last_ready", dict(profile_id=item["id"], choice=item["choice"])
    )
    assert owner.saved_choice() == item["choice"]
    owner.library.command(
        dict(action="delete", id=item["id"], revision=item["revision"])
    )
    assert owner.saved_choice() is None


@pytest.mark.parametrize(
    "case", ["same", "port", "stale", "unbound", "raced", "settings", "weights"]
)
def test_restart_hands_off_only_verified_profile(system, monkeypatch, case):
    import io
    import json

    owner = local_mac(system, monkeypatch)
    store = owner.store
    prefs = setup.preferences.read(store)
    profile = prefs["profile"]
    profile["port"] = int(system.url.split(":")[-1].split("/")[0])
    prefs = setup.preferences.save(store, prefs)
    choice = dict(
        variant="MLX Q4",
        intent="serve",
        **{k: profile[k] for k in ("context", "slots", "total_mib")},
    )
    plan = setup_plan.review(store, owner.connection, choice)
    initial = system.api.runtime_id
    ready = dict(
        profile_id="a",
        choice=plan["choice"],
        endpoint=system.url,
        settings_revision=prefs["revision"],
        launch_fingerprint=plan["launch_fingerprint"],
        result=dict(
            runtime_id="foreign" if case == "stale" else initial,
            profile=profile,
        ),
        build_id=setup.adaptive.build_id(),
    )
    with owner.library.edit() as library:
        library["items"].append(
            dict(id="a", name="Agent", choice=plan["choice"])
        )
    store.set("setup_last_ready", ready)
    if case == "port":
        profile["port"] = 18082 if profile["port"] != 18082 else 18083
        prefs = setup.preferences.save(store, dict(prefs, profile=profile))
    target = f"http://127.0.0.1:{profile['port']}/v1"
    monkeypatch.setattr(
        system.api, "stop_engine", lambda *_: None, raising=False
    )
    fresh = {}

    def replace(path, method, body, **kwargs):
        assert (
            path == "/nano/restart"
            and body["runtime_id"] == system.api.runtime_id
        )
        system.api.runtime_id += "x"
        rid = system.api.runtime_id
        store.set("local_endpoint", target)
        store.set(
            "setup_live_binding",
            dict(runtime=rid, report="bad" if case == "unbound" else rid),
        )
        if case == "raced":
            store.set("setup_last_ready", dict(ready, profile_id="newer"))
        if case == "settings":
            setup.preferences.save(store, prefs)
        fresh.update(
            runtime_id=rid,
            engine_profile=dict(body["profile"], weight_release="other")
            if case == "weights"
            else body["profile"],
            context=profile["context"],
            startup=dict(runtime_id=rid, report_id=rid),
        )
        return io.BytesIO(
            json.dumps(dict(runtime_id=rid, endpoint=target)).encode()
        )

    with monkeypatch.context() as patch:
        patch.setattr(owner.connection, "open", replace)
        patch.setattr(setup.Connection, "request", lambda self, *a, **k: fresh)
        for _ in range(2 if case == "same" else 1):
            owner.restart(
                dict(
                    runtime_id=system.api.runtime_id, revision=prefs["revision"]
                )
            )
    actual = store.setting("setup_last_ready")
    if case in ("same", "port"):
        assert (
            actual["result"]["runtime_id"]
            == actual["report_id"]
            == system.api.runtime_id
        )
        assert actual["endpoint"] == target
        assert actual["settings_revision"] == prefs["revision"]
        assert (
            actual["launch_fingerprint"]
            == setup_plan.review(store, owner.connection, plan["choice"])[
                "launch_fingerprint"
            ]
        )
    else:
        assert actual == (
            dict(ready, profile_id="newer") if case == "raced" else ready
        )
    if case != "port":
        with login(system) as client:
            status = client.get("/api/local-server").json()
            assert status["can_switch"] is (case == "same")
            if case == "same":
                assert status["profile_name"] == "Agent"


@pytest.mark.parametrize("ram", [16, 32, 64, 96])
def test_refit_default_requires_a_compatible_signed_channel(
    system, monkeypatch, ram
):
    owner = local_mac(system, monkeypatch, ram, lts=True)
    facts = setup_plan.overview(owner.store)
    assert facts["recommended_release"] == "iq1-research-v1"
    capped = setup_plan.overview(owner.store, overrides={"total_mib": 12288})
    assert capped["recommended_release"] == facts["recommended_release"]
    monkeypatch.setattr(
        setup_plan.weight_channels, "overview", lambda store: {"weights": []}
    )
    assert setup_plan.overview(owner.store)["recommended_release"] is None
