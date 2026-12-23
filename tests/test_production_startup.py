"""The product must verify each worker before it admits normal requests."""

from unittest.mock import Mock

import pytest

from evoninfer import preferences, selfcheck, setup_runtime
from evoninfer.engine.host import EngineHost


def test_private_startup_binds_report_and_isolates_usage(system, monkeypatch):
    monkeypatch.setattr(selfcheck.setup_plan.memory, "pressure", lambda: 1)
    system.backend.profile = {
        "compact_prefill": True,
        "persistent_prefix": True,
        "recirculation": False,
    }
    selfcheck.qualify(system.store, system.backend, "new-generation")
    receipt = system.store.setting(selfcheck.HISTORY)[0]
    assert receipt["runtime_id"] == "new-generation"
    assert receipt["status"] == "partial"
    assert "Model integrity" in receipt["decision"]
    assert receipt["active"] == system.backend.profile
    assert receipt["id"] == system.backend.startup["report_id"]
    assert receipt["checks"][-1]["status"] == "pass"
    assert not system.store.rows("traces")
    assert (
        selfcheck.startup_result(system.studio.connection, system.store) is None
    )
    system.api.runtime_id = "new-generation"
    assert (
        selfcheck.startup_result(system.studio.connection, system.store)["text"]
        == "42"
    )
    monkeypatch.setattr(
        setup_runtime.evaluation,
        "grade_case",
        lambda *_: dict(passed=False, detail="wrong receipt"),
    )
    with pytest.raises(ValueError, match="Agent verification"):
        selfcheck.qualify(system.store, system.backend, "failed-generation")
    assert not system.store.setting("setup_live_binding")
    failed = system.store.setting(selfcheck.HISTORY)[0]
    assert failed["status"] == "fail" and "blocked" in failed["decision"]


def test_failed_report_prevents_admission_and_preserves_previous_profile(
    system, monkeypatch
):
    def fail(*args, **kwargs):
        raise OSError("Cannot save report")

    monkeypatch.setattr(selfcheck, "_save", fail)
    system.store.set("setup_last_ready", {"choice": "previous"})
    backend = system.backend
    backend.guard = Mock()
    backend.guard.blocked = False
    backend.guard.snapshot.return_value = {}
    backend.close = Mock()
    backend.gate.shutdown = Mock()
    backend.gate.wait_idle = Mock()
    with pytest.raises(OSError, match="Cannot save report"):
        EngineHost(
            preferences.DEFAULTS | {"port": 0},
            system.key,
            system.store,
            lambda _: backend,
            qualify=selfcheck.qualify,
        )
    backend.close.assert_called_once()
    assert system.store.setting("setup_last_ready") == {"choice": "previous"}


@pytest.mark.parametrize(
    ("admission", "exit_status", "expected"),
    [
        ("iq1-research-v1", None, "pass"),
        ("other", None, "partial"),
        ("iq1-research-v1", 1, "partial"),
        (None, None, "partial"),
    ],
)
def test_signed_startup_requires_matching_live_reader(
    system, monkeypatch, admission, exit_status, expected
):
    monkeypatch.setattr(selfcheck.setup_plan.memory, "pressure", lambda: 1)
    system.backend.profile = {
        "weight_release": "iq1-research-v1",
        "engine_limit_bytes": 12 << 30,
    }
    reader = Mock(verified_weight_release=admission)
    reader.process.pid = 12345
    reader.process.poll.return_value = exit_status
    monkeypatch.setattr(system.backend, "native", reader, raising=False)
    selfcheck.qualify(system.store, system.backend, "signed-generation")
    receipt = system.store.setting(selfcheck.HISTORY)[0]
    assert receipt["status"] == expected
    if expected == "pass":
        from evoninfer import weight_channels

        assert receipt["snapshots"] == [
            {
                "name": admission,
                "revision": weight_channels.entry(admission)["revision"],
            }
        ]
    else:
        assert not receipt.get("snapshots")
