"""Verify context fitting and owner-initiated reloads through the serving listener."""

import secrets
import socket
import threading
from types import SimpleNamespace
from unittest.mock import Mock

import httpx
import pytest

from evoninfer import config, keys, preferences
from evoninfer.bot_gateway import reply_budget
from evoninfer.engine.admission import FusedGate
from evoninfer.engine.host import EngineHost
from evoninfer.store import Store
from evoninfer.vendor.qwen4_adapter import ContextLengthExceeded, Qwen4Backend


def test_bot_only_fits_the_output_that_fits_after_tokenization():
    tokenizer = Mock()
    tokenizer.encode.return_value = [2] * 110
    engine = Qwen4Backend(tokenizer, [], 128, [], 256, maximum=64)
    request = {
        "model": config.MODEL,
        "messages": [{"role": "user", "content": "Notes"}],
        "max_tokens": 32,
    }
    with pytest.raises(ContextLengthExceeded, match="prompt uses 110 tokens"):
        engine.prepare(request)
    request["nanoattention_options"] = {"fit_output_to_context": True}
    assert engine.prepare(request)["budget"] == 18
    tokenizer.encode.return_value = [2] * 128
    with pytest.raises(ContextLengthExceeded, match="Shorten the input"):
        engine.prepare(request)
    capped = {"max_tokens": 9000, "max_completion_tokens": 9000}
    reply_budget(capped, 4096)
    assert set(capped.values()) == {4096}


def test_defaults_respect_the_mac_and_configured_budget(tmp_path, monkeypatch):
    store = Store(tmp_path / "settings.db")
    for name in preferences.ENV.values():
        monkeypatch.delenv(name, raising=False)
    identity = {"ram_bytes": 96 * 2**30, "arch": "arm64", "os": "macOS 26"}
    monkeypatch.setattr(preferences.hardware, "identity", lambda: identity)
    assert preferences.read(store)["profile"]["context"] == 65536
    assert (
        preferences.launch(store, SimpleNamespace(total_mib=32 * 1024))[
            "context"
        ]
        == 16384
    )
    identity["ram_bytes"] = 48 * 2**30
    assert preferences.read(store)["profile"]["context"] == 16384
    identity["ram_bytes"] = 64 * 2**30
    assert preferences.read(store)["profile"]["context"] == 32768
    assert (
        preferences.launch(store, SimpleNamespace(metal_limit_mib=40000))[
            "context"
        ]
        == 16384
    )
    assert (
        preferences.launch(store, SimpleNamespace(context=8192))["context"]
        == 8192
    )
    profile = preferences.read(store)
    profile["profile"]["context"] = 8192
    preferences.save(store, profile)
    assert (
        preferences.launch(store, SimpleNamespace(total_mib=32 * 1024))[
            "context"
        ]
        == 8192
    )


def test_owner_restart_preserves_the_current_engine_on_refusal(
    tmp_path, monkeypatch
):
    if not config.native_library().exists():
        pytest.skip(
            "Build the native admission library for the socket restart test"
        )
    for name in preferences.ENV.values():
        monkeypatch.delenv(name, raising=False)
    store = Store(tmp_path / "engine.db")
    owner = secrets.token_urlsafe(32)
    created = []

    def build(profile):
        backend = Mock()
        backend.gate = FusedGate(2)
        backend.guard.blocked = False
        backend.profile = profile.copy()
        created.append(backend)
        return backend

    host = EngineHost(preferences.DEFAULTS | {"port": 0}, owner, store, build)
    host.server.timeout = host.timeout = 0.03
    endpoint = host.url(host.server)[:-3]
    done = threading.Event()

    def serve():
        while not done.is_set():
            host.handle_request()

    thread = threading.Thread(target=serve)
    thread.start()
    try:
        rid = host.server.runtime_id
        profile = preferences.DEFAULTS | {
            "port": host.server.server_port,
            "context": 65536,
            "max_tokens": 8192,
            "effort": "high",
            "slots": 2,
        }
        with httpx.Client(
            base_url=endpoint,
            headers={"Authorization": "Bearer " + owner},
            trust_env=False,
        ) as client:
            cmd = {"profile": profile, "runtime_id": rid}
            family = keys.issue(store, "Family")
            assert (
                client.post(
                    "/nano/restart",
                    json=cmd,
                    headers={"Authorization": "Bearer " + family["key"]},
                ).status_code
                == 403
            )
            assert (
                client.post(
                    "/nano/restart", json=cmd | {"runtime_id": "stale"}
                ).status_code
                == 409
            )
            gate = created[0].gate
            assert gate.acquire()
            try:
                assert (
                    client.post("/nano/restart", json=cmd).json()["error"][
                        "code"
                    ]
                    == "engine_busy"
                )
            finally:
                gate.release()
            with socket.socket() as occupied:
                occupied.bind(("127.0.0.1", 0))
                occupied.listen()
                moved_port = occupied.getsockname()[1]
                moved = profile | {"port": moved_port}
                assert (
                    client.post(
                        "/nano/restart", json=cmd | {"profile": moved}
                    ).json()["error"]["code"]
                    == "port_unavailable"
                )
            assert gate.acquire()
            gate.release()
            first = client.post("/nano/restart", json=cmd)
            first.raise_for_status()
            next_id = first.json()["runtime_id"]
            assert next_id != rid and host.server.backend.profile == profile
            created[0].close.assert_called_once()
            second = client.post(
                "/nano/restart", json={"runtime_id": next_id, "profile": moved}
            )
            second.raise_for_status()
            assert (
                second.json()["endpoint"] == f"http://127.0.0.1:{moved_port}/v1"
            )
            assert store.setting("local_endpoint") == second.json()["endpoint"]
            with httpx.Client(
                base_url=second.json()["endpoint"][:-3],
                trust_env=False,
                headers={"Authorization": "Bearer " + owner},
            ) as moved_client:

                def stop(identity):
                    return moved_client.post(
                        "/nano/stop", json={"runtime_id": identity}
                    )

                assert stop(rid).status_code == 409
                live_id = host.server.runtime_id
                gate = host.server.backend.gate
                assert gate.acquire()
                try:
                    assert (
                        stop(live_id).json()["error"]["code"] == "engine_busy"
                    )
                finally:
                    gate.release()
                assert stop(live_id).json()["stopping"]
                assert not gate.acquire()
            created[1].close.assert_called_once()
    finally:
        done.set()
        thread.join(timeout=2)
        host.server_close()
    assert not thread.is_alive()
    created[-1].close.assert_called_once()


@pytest.mark.parametrize(
    ("long_window", "context", "slots", "reason"),
    [
        (True, 65536, 2, "022"),
        (True, 65536, 1, "022"),
        (True, 32768, 2, "022"),
        (False, 32768, 1, "023"),
        (False, 16384, 2, "023"),
    ],
)
def test_gguf_restart_refuses_before_pause_and_reports_settings(
    system, monkeypatch, long_window, context, slots, reason
):
    from test_studio import login

    from evoninfer import hardware

    mac = dict(
        chip="Apple M1 Max",
        ram_bytes=64 << 30,
        os="macOS 27.2.1",
        arch="arm64",
        gpu_cores=32,
    )
    monkeypatch.setattr(hardware, "identity", lambda: mac)
    monkeypatch.setattr(hardware, "sample", lambda: mac)
    system.store.set("local_endpoint", system.url)
    rid = system.api.runtime_id
    live = dict(
        disk_backed=True,
        experimental_window=long_window,
        weight_release="iq1-research-v1",
        dflash=False,
        slots=1,
        context=32768 if long_window else 16384,
    )
    system.backend.profile = live
    system.backend.gate = Mock()
    host = EngineHost.__new__(EngineHost)
    host.server = system.api
    host.lock = threading.Lock()
    host.stop_requested = host.closed = False
    host.pending = None
    monkeypatch.setattr(
        system.api, "restart_engine", host.restart, raising=False
    )
    system.store.set(
        "setup_last_ready",
        dict(
            result=dict(runtime_id=rid, profile=live),
            choice=dict(variant="GGUF UD-IQ1_S", library="/Users/private"),
        ),
    )
    saved = preferences.save(
        system.store,
        dict(
            profile=dict(
                preferences.DEFAULTS,
                context=context,
                slots=slots,
                max_tokens=8192,
                effort="high",
            ),
            revision=0,
        ),
    )
    with login(system) as client:
        limits = client.get("/api/diagnostics").json()["restart_limits"]
        assert limits == dict(
            min_context=32768 if long_window else 128,
            max_context=live["context"],
            slots=1,
        )
        reply = client.post(
            "/api/engine/restart",
            json=dict(runtime_id=rid, revision=saved["revision"]),
        )
        assert reply.status_code == 409
        error = reply.json()["error"]
        assert error["code"] == (
            "gguf_fixed_window" if long_window else "gguf_small_window"
        )
        public = error["diagnostic"]
        assert public["code"] == "EVON-SRV-" + reason
        assert public["weights"] == "MemoryLake-Agent-IQ1"
        assert public["context"] == context and public["slots"] == slots
        assert public["max_tokens"] == 8192 and public["effort"] == "high"
        assert "private" not in reply.text
    assert system.api.runtime_id == rid and host.pending is None
    system.backend.gate.pause_if_idle.assert_not_called()
